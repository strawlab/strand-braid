// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    convert::TryInto,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use tracing::{error, warn};

use machine_vision_formats as formats;

use ci2::{AcquisitionMode, AutoMode, DynamicFrameWithInfo, HostTimingInfo, TriggerMode};
use formats::PixFmt;

use std::sync::mpsc::{Receiver, SyncSender};
use strand_dynamic_frame::DynamicFrameOwned;

// Number of frames to allocate for the Vimba driver.
const N_BUFFER_FRAMES: usize = 10;
// Number of slots to allocate purely within rust.
const N_CHANNEL_FRAMES: usize = 10;

struct FrameSender {
    handle: CamHandle,
    tx: SyncSender<std::result::Result<InvalidHostFramenumber, ci2::Error>>,
}

struct CamHandle {
    inner: vmbc_sys::VmbHandle_t,
}

unsafe impl Sync for CamHandle {}
unsafe impl Send for CamHandle {}

/// The Vimba SDK shared library, loaded once by [new_module]. Loading the SDK
/// can fail (e.g. it is not installed); that fallible step is handled in
/// [new_module] so that the rest of the code can access the library infallibly
/// via [vimba_lib].
static VIMBA_LIB: OnceLock<vimba::VimbaLibrary> = OnceLock::new();
static IS_DONE: AtomicBool = AtomicBool::new(false);
static SENDERS: Mutex<Vec<FrameSender>> = Mutex::new(Vec::new());

/// Access the Vimba library that [new_module] loaded.
///
/// Panics if called before a successful [new_module], which the code guarantees:
/// a [WrappedModule] (the only entry point to this backend) can only be obtained
/// from [new_module], which loads the library first.
fn vimba_lib() -> &'static vimba::VimbaLibrary {
    VIMBA_LIB
        .get()
        .expect("Vimba library accessed before new_module() loaded it")
}

/// convert vimba::Error to ci2::Error
fn ve2ce(orig: vimba::Error) -> ci2::Error {
    // If `orig` contains a backtrace, the Debug reprepresentation has it, so it
    // will get included as a string to the error here. TODO: `anyhow::Error`
    // should use the backtrace in `orig` (without converting it to a String).
    ci2::Error::from(anyhow::anyhow!("vimba::Error: {orig:?}"))
}

/// # Safety
/// For a non-null buffer, the announced allocation must contain bufferSize
/// initialized bytes and be exclusively held by this callback until requeue.
unsafe fn copy_image(frame: &vmbc_sys::VmbFrame_t) -> ci2::Result<DynamicFrameOwned> {
    let invalid = || {
        ci2::Error::SingleFrameError(format!(
            "Invalid Vimba image layout: {}x{}, pixel format {}, buffer size {}",
            frame.width, frame.height, frame.pixelFormat, frame.bufferSize
        ))
    };
    let format = vimba::pixel_format_code(frame.pixelFormat).map_vimba_err()?;
    let stride = (frame.width as usize)
        .checked_mul(format.bits_per_pixel() as usize)
        .ok_or_else(invalid)?
        / 8;
    let len = stride
        .checked_mul(frame.height as usize)
        .ok_or_else(invalid)?;
    let capacity = frame.bufferSize as usize;
    if frame.buffer.is_null() || len == 0 || capacity > isize::MAX as usize {
        return Err(invalid());
    }
    // A payload may also contain chunk data. Only infer the start when
    // the whole payload is exactly one tightly packed image.
    let offset = if frame.receiveFlags & vmbc_sys::VmbFrameFlagsType::VmbFrameFlagsImageData.0 != 0
    {
        frame
            .imageData
            .addr()
            .checked_sub(frame.buffer.addr())
            .ok_or_else(invalid)?
    } else if len == capacity {
        0
    } else {
        return Err(invalid());
    };
    let end = offset
        .checked_add(len)
        .filter(|&end| end <= capacity)
        .ok_or_else(invalid)?;
    // SAFETY: Use the announced allocation's provenance and the checked range.
    let data = unsafe { std::slice::from_raw_parts(frame.buffer.cast::<u8>(), capacity) };
    DynamicFrameOwned::from_buf(
        frame.width,
        frame.height,
        stride,
        data[offset..end].to_vec(),
        format,
    )
    .ok_or_else(invalid)
}

// Safety requirements are those of callback_c.
unsafe fn callback_rust(
    camera_handle: vmbc_sys::VmbHandle_t,
    frame: *mut vmbc_sys::VmbFrame_t,
) -> ci2::Result<()> {
    let now = jiff::Timestamp::now(); // earliest possible timestamp
    if !IS_DONE.load(Ordering::Relaxed) {
        // SAFETY: The SDK owns the descriptor and gives us access until requeue.
        let received = unsafe { frame.as_ref() }.ok_or("Vimba callback received a null frame")?;
        let frame_status = received.receiveStatus;
        let msg = if frame_status == vmbc_sys::VmbFrameStatusType::VmbFrameStatusComplete {
            let flags = received.receiveFlags;
            let frame_id = if flags & vmbc_sys::VmbFrameFlagsType::VmbFrameFlagsFrameID.0 != 0 {
                received.frameID
            } else {
                eprintln!("no frame number data in frame");
                0
            };

            let device_timestamp =
                if flags & vmbc_sys::VmbFrameFlagsType::VmbFrameFlagsTimestamp.0 != 0 {
                    received.timestamp
                } else {
                    eprintln!("no timestamp data in frame");
                    0
                };

            // SAFETY: The SDK has completed this frame, and it has not been requeued.
            unsafe { copy_image(received) }.map(|image| {
                InvalidHostFramenumber(DynamicFrameWithInfo {
                    image: Arc::new(image),
                    host_timing: HostTimingInfo {
                        fno: 0, // will be fixed later
                        datetime: now,
                    },
                    backend_data: Some(Box::new(ci2_vimba_types::VimbaExtra {
                        frame_id,
                        device_timestamp,
                    })),
                })
            })
        } else {
            let str_msg = match frame_status {
                vmbc_sys::VmbFrameStatusType::VmbFrameStatusIncomplete => {
                    "Frame could not be filled to the end"
                }
                vmbc_sys::VmbFrameStatusType::VmbFrameStatusTooSmall => {
                    "Frame buffer was too small"
                }
                vmbc_sys::VmbFrameStatusType::VmbFrameStatusInvalid => "Frame buffer was invalid",
                other => {
                    if other == -4 {
                        eprintln!("undocumented frame status -4: was VmbShutdown() called?");
                    }
                    panic!("undocumented frame status received {}", other);
                }
            };
            Err(ci2::Error::SingleFrameError(str_msg.into()))
        };

        // Enqueue frame again.
        let err_code = {
            unsafe {
                vimba_lib()
                    .vimba_lib
                    .VmbCaptureFrameQueue(camera_handle, frame, Some(callback_c))
            }
        };

        if err_code != vmbc_sys::VmbErrorType::VmbErrorSuccess {
            let e = vimba::Error::from(vimba::VimbaError::from(err_code));
            return Err(ve2ce(e));
        }

        let tx = {
            // In this scope, we keep the lock on the SENDERS mutex.
            let vec_senders = &mut *SENDERS.lock().unwrap();
            if let Some(idx) = vec_senders
                .iter()
                .position(|x| x.handle.inner == camera_handle)
            {
                let sender = &vec_senders[idx];
                sender.tx.clone()
            } else {
                return Err(ci2::Error::from(format!(
                    "CB: no sender found for camera: {:?}",
                    camera_handle
                )));
            }
        };

        match tx.try_send(msg) {
            Ok(()) => {}
            Err(std::sync::mpsc::TrySendError::Full(_msg)) => {
                warn!("channel full");
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_frame_result)) => {
                error!("disconnected channel");
                IS_DONE.store(true, Ordering::Relaxed); // indicate we are done
            }
        }
    }
    Ok(())
}

/// # Safety
///
/// The camera and frame must belong to an active SDK callback. The descriptor
/// and its initialized buffer must remain valid and stable until requeue.
///
/// This function will not propagate panics that happen in the callback, but it
/// should print an error to stderr and then soon stop further image-ready
/// callbacks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn callback_c(
    camera_handle: vmbc_sys::VmbHandle_t,
    _stream_handle: vmbc_sys::VmbHandle_t,
    frame: *mut vmbc_sys::VmbFrame_t,
) {
    match std::panic::catch_unwind(|| {
        unsafe { callback_rust(camera_handle, frame) }.unwrap();
    }) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("CB: Error: Panic {:?}", e);
            IS_DONE.store(true, Ordering::Relaxed); // indicate we are done.
        }
    }
}

trait ExtendedError<T> {
    fn map_vimba_err(self) -> ci2::Result<T>;
}

impl<T> ExtendedError<T> for std::result::Result<T, vimba::Error> {
    fn map_vimba_err(self) -> ci2::Result<T> {
        self.map_err(ve2ce)
    }
}

pub type Result<M> = std::result::Result<M, vimba::Error>;

#[derive(Clone)]
pub struct WrappedModule {}

impl WrappedModule {
    fn camera_infos(&self) -> ci2::Result<Vec<VimbaCameraInfo>> {
        let n_cams = vimba_lib().n_cameras().map_vimba_err()?;
        let vimba_infos = vimba_lib().camera_info(n_cams).map_vimba_err()?;

        let infos = vimba_infos
            .into_iter()
            .map(|info| {
                let serial = info.serial_string;
                let model = info.camera_name;
                let vendor = "Allied Vision".to_string(); // TODO: read this
                let name = info.camera_id_string;
                VimbaCameraInfo {
                    name,
                    serial,
                    model,
                    vendor,
                }
            })
            .collect();
        Ok(infos)
    }
}

/// Whether `dir` contains a Vimba GenTL transport layer (a `Vimba*.cti` file).
fn dir_has_vimba_transport_layer(dir: &std::path::Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        name.starts_with("Vimba") && name.ends_with(".cti")
    })
}

/// A hint about `GENICAM_GENTL64_PATH` if no Vimba GenTL transport layer appears
/// to be reachable through it.
///
/// The Vimba SDK locates its GenTL *transport layers* (`Vimba*.cti` files) via
/// the `GENICAM_GENTL64_PATH` environment variable. If that variable is unset,
/// or set but does not include a directory containing a Vimba transport layer
/// (for example it only lists another vendor's GenTL producers), `VmbStartup`
/// fails with `VmbErrorNoTL`. In that case this returns a hint to finish the
/// Vimba SDK installation; otherwise it returns `None`.
fn gentl_path_hint() -> Option<String> {
    let has_vimba_tl = std::env::var_os("GENICAM_GENTL64_PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir_has_vimba_transport_layer(&dir)))
        .unwrap_or(false);
    if has_vimba_tl {
        return None;
    }

    let installer = std::cfg_select! {
        target_os = "linux" => "Complete the Vimba SDK installation by running its GenTL path \
            installer (for example `sudo /opt/VimbaX_2024-1/cti/Install_GenTL_Path.sh`) and \
            then starting a new login shell so that `/etc/profile.d/VimbaX_GenTL_Path_64bit.sh` \
            sets the variable.",
        _ => "Complete the Vimba SDK installation as described in Allied Vision's \
            documentation so that this variable is set.",
    };

    Some(format!(
        "The GENICAM_GENTL64_PATH environment variable does not point to a Vimba GenTL \
         transport layer, which is the usual cause of VmbErrorNoTL. {installer}"
    ))
}

pub fn new_module() -> ci2::Result<WrappedModule> {
    // Load the Vimba SDK now, so that a missing or unloadable SDK is reported as
    // a clean error here rather than panicking on first use deeper in the code.
    // This is the single fallible initialization point; all later accesses go
    // through the infallible [vimba_lib].
    if VIMBA_LIB.get().is_none() {
        let lib = vimba::VimbaLibrary::new().map_err(|e| {
            let mut msg = format!(
                "Could not initialize the Allied Vision Vimba SDK (is it installed?). \
                 The underlying error was: {e:?}"
            );
            if let Some(hint) = gentl_path_hint() {
                msg = format!("{msg}\n\nHint: {hint}");
            }
            ci2::Error::from(anyhow::anyhow!(msg))
        })?;
        // Ignore the error if another thread won the race: in that case `lib` is
        // dropped here. `new_module` is effectively called once per process, so
        // this does not happen in practice.
        let _ = VIMBA_LIB.set(lib);
    }
    Ok(WrappedModule {})
}

pub struct VimbaTerminateGuard {
    already_dropped: bool,
}

impl Drop for VimbaTerminateGuard {
    fn drop(&mut self) {
        if !self.already_dropped {
            // Only shut down if the library was actually loaded. Use `get()`
            // (not the panicking `vimba_lib()`) so dropping never panics.
            if let Some(lib) = VIMBA_LIB.get() {
                unsafe {
                    lib.shutdown();
                }
            }
            self.already_dropped = true;
        }
    }
}

pub fn make_singleton_guard(
    _vimba_module: &dyn ci2::CameraModule<CameraType = WrappedCamera<'static>, Guard = VimbaTerminateGuard>,
) -> ci2::Result<VimbaTerminateGuard> {
    Ok(VimbaTerminateGuard {
        already_dropped: false,
    })
}

impl<'a> ci2::CameraModule for &'a WrappedModule {
    // The camera borrows from `VIMBA_LIB`, which is a `'static` `OnceLock`, so
    // the camera type carries no borrow from the module reference. Pinning it to
    // `'static` makes this backend's shape match the Pylon backend (no lifetime
    // parameter on the camera type).
    type CameraType = WrappedCamera<'static>;
    type Guard = VimbaTerminateGuard;

    fn name(self: &&'a WrappedModule) -> &'static str {
        "vimba"
    }
    fn camera_infos(self: &&'a WrappedModule) -> ci2::Result<Vec<Box<dyn ci2::CameraInfo>>> {
        let vec1 = WrappedModule::camera_infos(self)?;
        let infos = vec1
            .into_iter()
            .map(|vci| {
                let pci = Box::new(vci);
                let ci: Box<dyn ci2::CameraInfo> = pci; // explicitly perform type erasure
                ci
            })
            .collect();
        Ok(infos)
    }
    fn camera(self: &mut &'a WrappedModule, name: &str) -> ci2::Result<Self::CameraType> {
        let camera = vimba::Camera::open(name, vimba::access_mode::FULL, &vimba_lib().vimba_lib)
            .map_vimba_err()?;

        let vimba_infos = WrappedModule::camera_infos(self)?;
        let mut my_info = None;
        for ci in vimba_infos.into_iter() {
            if ci.name.as_str() == name {
                my_info = Some(ci);
                break;
            }
        }
        let info = my_info.unwrap();

        let rx = {
            // In this scope, we keep the lock on the SENDERS mutex.
            let vec_senders = &mut *SENDERS.lock().unwrap();
            let (tx, rx) = std::sync::mpsc::sync_channel(N_CHANNEL_FRAMES);
            let sender = FrameSender {
                handle: CamHandle {
                    inner: camera.handle(),
                },
                tx,
            };
            vec_senders.push(sender);
            rx
        };

        Ok(WrappedCamera {
            camera: Arc::new(Mutex::new(camera)),
            acquisition_started: false,
            info,
            frames: Vec::with_capacity(N_BUFFER_FRAMES),
            rx,
            store_fno: 0,
        })
    }

    fn settings_file_extension(&self) -> &str {
        "xml"
    }
}

#[derive(Debug)]
pub struct VimbaCameraInfo {
    name: String,
    serial: String,
    model: String,
    vendor: String,
}

impl ci2::CameraInfo for VimbaCameraInfo {
    fn name(&self) -> &str {
        &self.name
    }
    fn serial(&self) -> &str {
        &self.serial
    }
    fn model(&self) -> &str {
        &self.model
    }
    fn vendor(&self) -> &str {
        &self.vendor
    }
}

/// newtype to indicate that framenumber must be updated
struct InvalidHostFramenumber(DynamicFrameWithInfo);

impl InvalidHostFramenumber {
    fn into_valid(self, fno: usize) -> DynamicFrameWithInfo {
        let mut result = self.0;
        result.host_timing.fno = fno;
        result
    }
}

pub struct WrappedCamera<'lib> {
    pub camera: Arc<Mutex<vimba::Camera<'lib>>>,
    pub info: VimbaCameraInfo,
    acquisition_started: bool,
    frames: Vec<vimba::Frame>,
    rx: Receiver<std::result::Result<InvalidHostFramenumber, ci2::Error>>,
    store_fno: usize,
}

fn _test_camera_is_send() {
    // Compile-time test to ensure WrappedCamera implements Send trait.
    fn implements<T: Send>() {}
    implements::<WrappedCamera>();
}

impl<'lib> ci2::CameraInfo for WrappedCamera<'lib> {
    fn name(&self) -> &str {
        self.info.name()
    }
    fn serial(&self) -> &str {
        self.info.serial()
    }
    fn model(&self) -> &str {
        self.info.model()
    }
    fn vendor(&self) -> &str {
        self.info.vendor()
    }
}

impl<'lib> ci2::Camera for WrappedCamera<'lib> {
    // ----- start: weakly typed but easier to implement API -----

    // fn feature_access_query(&self, name: &str) -> ci2::Result<ci2::AccessQueryResult> {
    //     let (is_readable, is_writeable) = self
    //         .camera
    //         .lock().unwrap()
    //         .feature_access_query(name)
    //         .map_vimba_err()?;
    //     Ok(ci2::AccessQueryResult {
    //         is_readable,
    //         is_writeable,
    //     })
    // }

    fn command_execute(&self, name: &str, _verify: bool) -> ci2::Result<()> {
        self.camera
            .lock()
            .unwrap()
            .command_run(name)
            .map_vimba_err()
    }

    fn feature_bool(&self, name: &str) -> ci2::Result<bool> {
        self.camera
            .lock()
            .unwrap()
            .feature_boolean(name)
            .map_vimba_err()
    }

    fn feature_bool_set(&self, name: &str, value: bool) -> ci2::Result<()> {
        self.camera
            .lock()
            .unwrap()
            .feature_boolean_set(name, value)
            .map_vimba_err()
    }

    fn feature_enum(&self, name: &str) -> ci2::Result<String> {
        self.camera
            .lock()
            .unwrap()
            .feature_enum(name)
            .map_vimba_err()
            .map(Into::into)
    }

    fn feature_enum_set(&self, name: &str, value: &str) -> ci2::Result<()> {
        self.camera
            .lock()
            .unwrap()
            .feature_enum_set(name, value)
            .map_vimba_err()
    }

    fn feature_float(&self, name: &str) -> ci2::Result<f64> {
        self.camera
            .lock()
            .unwrap()
            .feature_float(name)
            .map_vimba_err()
    }

    fn feature_float_set(&self, name: &str, value: f64) -> ci2::Result<()> {
        self.camera
            .lock()
            .unwrap()
            .feature_float_set(name, value)
            .map_vimba_err()
    }

    fn feature_int(&self, name: &str) -> ci2::Result<i64> {
        self.camera
            .lock()
            .unwrap()
            .feature_int(name)
            .map_vimba_err()
    }

    fn feature_int_set(&self, name: &str, value: i64) -> ci2::Result<()> {
        self.camera
            .lock()
            .unwrap()
            .feature_int_set(name, value)
            .map_vimba_err()
    }

    // ----- end: weakly typed but easier to implement API -----

    fn node_map_load(&self, settings: &str) -> std::result::Result<(), ci2::Error> {
        let dir = tempfile::tempdir()?;

        // write the settings to a file
        let settings_path = dir.path().join("settings.xml");
        {
            use std::io::Write;

            // The temporary file is open for writing in this scope.
            let mut file = std::fs::File::create(&settings_path)?;
            file.write_all(settings.as_bytes())?;
            file.flush()?;
            // When file goes out of scope, it will be closed.
        }

        let settings_settings = vimba::default_feature_persist_settings(); // let's get meta. settings to load the settings.
        self.camera
            .lock()
            .unwrap()
            .camera_settings_load(&settings_path, &settings_settings)
            .map_vimba_err()

        // tempdir will be closed and removed when it is dropped.
    }

    fn node_map_save(&self) -> std::result::Result<String, ci2::Error> {
        let dir = tempfile::tempdir()?;

        // write the settings to a file
        let settings_path = dir.path().join("settings.xml");

        let settings_settings = vimba::default_feature_persist_settings(); // let's get meta. settings to save the settings.
        self.camera
            .lock()
            .unwrap()
            .camera_settings_save(&settings_path, &settings_settings)
            .map_vimba_err()?;

        let buf = std::fs::read_to_string(&settings_path)?;
        Ok(buf)
        // tempdir will be closed and removed when it is dropped.
    }

    fn width(&self) -> std::result::Result<u32, ci2::Error> {
        Ok(self
            .camera
            .lock()
            .unwrap()
            .feature_int("Width")
            .map_vimba_err()?
            .try_into()?)
    }
    fn height(&self) -> std::result::Result<u32, ci2::Error> {
        Ok(self
            .camera
            .lock()
            .unwrap()
            .feature_int("Height")
            .map_vimba_err()?
            .try_into()?)
    }
    fn pixel_format(&self) -> std::result::Result<PixFmt, ci2::Error> {
        self.camera.lock().unwrap().pixel_format().map_vimba_err()
    }
    fn possible_pixel_formats(&self) -> std::result::Result<Vec<PixFmt>, ci2::Error> {
        let fmts = self
            .camera
            .lock()
            .unwrap()
            .feature_enum_range_query("PixelFormat")
            .map_vimba_err()?;
        Ok(fmts
            .iter()
            // This silently drops pixel formats that cannot be converted.
            .filter_map(|fmt_str| vimba::str_to_pixel_format(fmt_str).map_vimba_err().ok())
            .collect())
    }
    fn set_pixel_format(&mut self, pixfmt: PixFmt) -> std::result::Result<(), ci2::Error> {
        let pixfmt_vimba = vimba::pixel_format_to_str(pixfmt).map_vimba_err()?;
        self.camera
            .lock()
            .unwrap()
            .feature_enum_set("PixelFormat", pixfmt_vimba)
            .map_vimba_err()?;
        Ok(())
    }
    fn exposure_time(&self) -> std::result::Result<f64, ci2::Error> {
        self.camera
            .lock()
            .unwrap()
            .feature_float("ExposureTime")
            .map_vimba_err()
    }
    fn exposure_time_range(&self) -> std::result::Result<(f64, f64), ci2::Error> {
        self.camera
            .lock()
            .unwrap()
            .feature_float_range_query("ExposureTime")
            .map_vimba_err()
    }
    fn set_exposure_time(&mut self, value: f64) -> std::result::Result<(), ci2::Error> {
        self.camera
            .lock()
            .unwrap()
            .feature_float_set("ExposureTime", value)
            .map_vimba_err()
    }
    fn exposure_auto(&self) -> std::result::Result<AutoMode, ci2::Error> {
        let c = self.camera.lock().unwrap();
        let mystr = c.feature_enum("ExposureAuto").map_vimba_err()?;
        str_to_auto_mode(mystr)
    }
    fn set_exposure_auto(&mut self, value: AutoMode) -> std::result::Result<(), ci2::Error> {
        let valstr = auto_mode_to_str(value);
        let c = self.camera.lock().unwrap();
        c.feature_enum_set("ExposureAuto", valstr).map_vimba_err()
    }
    fn gain(&self) -> std::result::Result<f64, ci2::Error> {
        self.camera
            .lock()
            .unwrap()
            .feature_float("Gain")
            .map_vimba_err()
    }
    fn gain_range(&self) -> std::result::Result<(f64, f64), ci2::Error> {
        self.camera
            .lock()
            .unwrap()
            .feature_float_range_query("Gain")
            .map_vimba_err()
    }
    fn set_gain(&mut self, value: f64) -> std::result::Result<(), ci2::Error> {
        self.camera
            .lock()
            .unwrap()
            .feature_float_set("Gain", value)
            .map_vimba_err()
    }
    fn gain_auto(&self) -> std::result::Result<AutoMode, ci2::Error> {
        let c = self.camera.lock().unwrap();
        let mystr = c.feature_enum("GainAuto").map_vimba_err()?;
        str_to_auto_mode(mystr)
    }
    fn set_gain_auto(&mut self, value: AutoMode) -> std::result::Result<(), ci2::Error> {
        let valstr = auto_mode_to_str(value);
        let c = self.camera.lock().unwrap();
        c.feature_enum_set("GainAuto", valstr).map_vimba_err()
    }

    fn start_default_external_triggering(&mut self) -> std::result::Result<(), ci2::Error> {
        let restart = if self.acquisition_started {
            self.acquisition_stop()?;
            true
        } else {
            false
        };

        // The trigger selector must be set before the trigger mode.
        self.set_trigger_selector(ci2::TriggerSelector::FrameStart)?;
        {
            let c = self.camera.lock().unwrap();
            c.feature_enum_set("TriggerSource", "Line0")
                .map_vimba_err()?;
        }
        self.set_trigger_mode(ci2::TriggerMode::On)?;
        if restart {
            self.acquisition_start()?;
        }
        Ok(())
    }

    fn set_software_frame_rate_limit(
        &mut self,
        fps_limit: f64,
    ) -> std::result::Result<(), ci2::Error> {
        let restart = if self.acquisition_started {
            self.acquisition_stop()?;
            true
        } else {
            false
        };

        self.set_acquisition_frame_rate_enable(true)?;
        self.set_acquisition_frame_rate(fps_limit)?;

        if restart {
            self.acquisition_start()?;
        }
        Ok(())
    }

    fn trigger_mode(&self) -> std::result::Result<TriggerMode, ci2::Error> {
        let c = self.camera.lock().unwrap();
        let val = c.feature_enum("TriggerMode").map_vimba_err()?;
        match val {
            "Off" => Ok(ci2::TriggerMode::Off),
            "On" => Ok(ci2::TriggerMode::On),
            s => Err(ci2::Error::from(format!(
                "unexpected TriggerMode enum string: {}",
                s
            ))),
        }
    }
    fn set_trigger_mode(&mut self, val: TriggerMode) -> std::result::Result<(), ci2::Error> {
        let valstr = match val {
            ci2::TriggerMode::Off => "Off",
            ci2::TriggerMode::On => "On",
        };
        let c = self.camera.lock().unwrap();
        c.feature_enum_set("TriggerMode", valstr).map_vimba_err()
    }
    fn acquisition_frame_rate_enable(&self) -> std::result::Result<bool, ci2::Error> {
        self.camera
            .lock()
            .unwrap()
            .feature_boolean("AcquisitionFrameRateEnable")
            .map_vimba_err()
    }
    fn set_acquisition_frame_rate_enable(
        &mut self,
        value: bool,
    ) -> std::result::Result<(), ci2::Error> {
        self.camera
            .lock()
            .unwrap()
            .feature_boolean_set("AcquisitionFrameRateEnable", value)
            .map_vimba_err()
    }
    fn acquisition_frame_rate(&self) -> std::result::Result<f64, ci2::Error> {
        self.camera
            .lock()
            .unwrap()
            .feature_float("AcquisitionFrameRate")
            .map_vimba_err()
    }
    fn acquisition_frame_rate_range(&self) -> std::result::Result<(f64, f64), ci2::Error> {
        self.camera
            .lock()
            .unwrap()
            .feature_float_range_query("AcquisitionFrameRate")
            .map_vimba_err()
    }
    fn set_acquisition_frame_rate(&mut self, value: f64) -> std::result::Result<(), ci2::Error> {
        self.camera
            .lock()
            .unwrap()
            .feature_float_set("AcquisitionFrameRate", value)
            .map_vimba_err()
    }
    fn trigger_selector(&self) -> std::result::Result<ci2::TriggerSelector, ci2::Error> {
        let c = self.camera.lock().unwrap();
        let val = c.feature_enum("TriggerSelector").map_vimba_err()?;
        match val {
            "AcquisitionStart" => Ok(ci2::TriggerSelector::AcquisitionStart),
            "FrameBurstStart" => Ok(ci2::TriggerSelector::FrameBurstStart),
            "FrameStart" => Ok(ci2::TriggerSelector::FrameStart),
            "ExposureActive" => Ok(ci2::TriggerSelector::ExposureActive),
            s => Err(ci2::Error::from(format!(
                "unexpected TriggerSelector enum string: {}",
                s
            ))),
        }
    }
    fn set_trigger_selector(
        &mut self,
        val: ci2::TriggerSelector,
    ) -> std::result::Result<(), ci2::Error> {
        let valstr = match val {
            ci2::TriggerSelector::AcquisitionStart => "AcquisitionStart",
            ci2::TriggerSelector::FrameStart => "FrameStart",
            ci2::TriggerSelector::FrameBurstStart => "FrameBurstStart",
            ci2::TriggerSelector::ExposureActive => "ExposureActive",
            _ => {
                return Err(ci2::Error::from(format!(
                    "unknown TriggerSelector mode: {:?}",
                    val
                )));
            }
        };
        let c = self.camera.lock().unwrap();
        c.feature_enum_set("TriggerSelector", valstr)
            .map_vimba_err()
    }
    fn acquisition_mode(&self) -> std::result::Result<AcquisitionMode, ci2::Error> {
        let val = self
            .camera
            .lock()
            .unwrap()
            .feature_enum("AcquisitionMode")
            .map_vimba_err()?;
        Ok(match val {
            "Continuous" => AcquisitionMode::Continuous,
            "SingleFrame" => AcquisitionMode::SingleFrame,
            "MultiFrame" => AcquisitionMode::MultiFrame,
            val => {
                return Err(ci2::Error::from(format!(
                    "unknown AcquisitionMode: {:?}",
                    val
                )));
            }
        })
    }
    fn set_acquisition_mode(
        &mut self,
        value: AcquisitionMode,
    ) -> std::result::Result<(), ci2::Error> {
        let modes = self
            .camera
            .lock()
            .unwrap()
            .feature_enum_range_query("AcquisitionMode")
            .map_vimba_err()?;
        println!("modes {:?}", modes);

        let sval = match value {
            AcquisitionMode::Continuous => "Continuous",
            AcquisitionMode::SingleFrame => "SingleFrame",
            AcquisitionMode::MultiFrame => "MultiFrame",
        };
        self.camera
            .lock()
            .unwrap()
            .feature_enum_set("AcquisitionMode", sval)
            .map_vimba_err()
    }
    fn acquisition_start(&mut self) -> std::result::Result<(), ci2::Error> {
        IS_DONE.store(false, Ordering::Relaxed); // indicate we are done

        let camera = self.camera.lock().unwrap();

        for _ in 0..N_BUFFER_FRAMES {
            let buffer = camera.allocate_buffer().map_vimba_err()?;
            let mut frame = vimba::Frame::new(buffer);
            camera.frame_announce(&mut frame).map_vimba_err()?;
            self.frames.push(frame);
        }

        // -----

        {
            camera.capture_start().map_vimba_err()?;

            for frame in self.frames.iter_mut() {
                camera
                    .capture_frame_queue_with_callback(frame, Some(callback_c))
                    .map_vimba_err()?;
            }

            camera.command_run("AcquisitionStart").map_vimba_err()?;
        }

        self.acquisition_started = true;
        Ok(())
    }
    fn acquisition_stop(&mut self) -> std::result::Result<(), ci2::Error> {
        let camera = self.camera.lock().unwrap();

        IS_DONE.store(true, Ordering::Relaxed); // indicate we are done

        {
            camera.command_run("AcquisitionStop").map_vimba_err()?;
            camera.capture_end().map_vimba_err()?;
            camera.capture_queue_flush().map_vimba_err()?;
            for mut frame in self.frames.drain(..) {
                camera.frame_revoke(&mut frame).map_vimba_err()?;
            }
        }
        self.acquisition_started = false;
        Ok(())
    }
    fn next_frame(&mut self) -> std::result::Result<DynamicFrameWithInfo, ci2::Error> {
        let msg = match self.rx.recv() {
            Ok(msg) => msg,
            Err(err) => {
                return Err(ci2::Error::BackendError(anyhow::anyhow!(
                    "Error receiving frame : {}",
                    err
                )));
            }
        };
        let frame = msg?.into_valid(self.store_fno);
        self.store_fno += 1;
        Ok(frame)
    }
}

fn str_to_auto_mode(val: &str) -> ci2::Result<ci2::AutoMode> {
    match val {
        "Off" => Ok(ci2::AutoMode::Off),
        "Once" => Ok(ci2::AutoMode::Once),
        "Continuous" => Ok(ci2::AutoMode::Continuous),
        s => Err(ci2::Error::from(format!(
            "unexpected AutoMode enum string: {}",
            s
        ))),
    }
}

fn auto_mode_to_str(value: ci2::AutoMode) -> &'static str {
    use ci2::AutoMode::*;
    match value {
        Off => "Off",
        Once => "Once",
        Continuous => "Continuous",
    }
}

#[test]
fn copy_before_requeue() -> anyhow::Result<()> {
    use formats::{ImageData, pixel_format::Mono8};
    let mut buffer = [99u8, 1, 2, 3, 4, 88];
    // SAFETY: VmbFrame contains only raw pointers and integer fields.
    let mut frame: vmbc_sys::VmbFrame_t = unsafe { std::mem::zeroed() };
    frame.buffer = buffer.as_mut_ptr().cast();
    frame.bufferSize = buffer.len() as u32;
    frame.pixelFormat = vmbc_sys::VmbPixelFormatType::VmbPixelFormatMono8;
    frame.width = 2;
    frame.height = 2;
    // SAFETY: Every non-null buffer below refers to the initialized array.
    unsafe {
        assert!(copy_image(&frame).is_err()); // ambiguous extra bytes
        frame.receiveFlags = vmbc_sys::VmbFrameFlagsType::VmbFrameFlagsImageData.0;
        frame.imageData = frame.buffer.cast::<u8>().wrapping_add(1);
        let image = copy_image(&frame)?;
        frame.imageData = frame.buffer.cast::<u8>().wrapping_add(3);
        assert!(copy_image(&frame).is_err());
        frame.receiveFlags = 0;
        frame.bufferSize = 4;
        assert!(copy_image(&frame).is_ok());
        frame.bufferSize = 3;
        assert!(copy_image(&frame).is_err());
        frame.buffer = std::ptr::null_mut();
        assert!(copy_image(&frame).is_err());
        buffer.fill(0);
        assert_eq!(
            image.as_static::<Mono8>().unwrap().image_data(),
            &[1, 2, 3, 4]
        );
    }
    Ok(())
}
