// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use machine_vision_formats as formats;

use anyhow::Context;
use std::sync::{Arc, Mutex};

use ci2::{
    AcquisitionMode, AutoMode, DynamicFrameWithInfo, HostTimingInfo, TriggerMode, TriggerSelector,
};
use pylon_shimload::HasProperties;
use strand_dynamic_frame::DynamicFrameOwned;

trait ExtendedError<T> {
    fn map_pylon_err(self) -> ci2::Result<T>;
}

impl<T> ExtendedError<T> for std::result::Result<T, pylon_shimload::PylonError> {
    fn map_pylon_err(self) -> ci2::Result<T> {
        self.map_err(|pylon_error| ci2::Error::BackendError(anyhow::Error::new(pylon_error)))
    }
}

pub type Result<M> = std::result::Result<M, Error>;

const BAD_FNO: usize = usize::MAX;

mod feature_cache;
use feature_cache::*;

#[derive(thiserror::Error, Debug)]
pub enum Error {
    #[error("Pylon error: {source}")]
    PylonError {
        #[from]
        source: pylon_shimload::PylonError,
    },
    #[error("int parse error: {source}")]
    IntParseError {
        #[from]
        source: std::num::ParseIntError,
    },
    #[error("other error: {msg}")]
    OtherError { msg: String },
}

impl From<Error> for ci2::Error {
    fn from(orig: Error) -> ci2::Error {
        ci2::Error::BackendError(orig.into())
    }
}

pub struct WrappedModule {}

fn to_name(info: &pylon_shimload::DeviceInfo) -> String {
    // TODO: make ci2 cameras have full_name and friendly_name attributes?
    // &info.property_value("FullName").unwrap()
    let serial = &info.property_value("SerialNumber").unwrap();
    let vendor = &info.property_value("VendorName").unwrap();
    format!("{}-{}", vendor, serial)
}

/// Name of the environment variable `pylon-shimload` reads to find the shim.
pub const SHIM_ENV_VAR: &str = "PYLON_CABI";

/// Find a Pylon C-ABI shim library bundled next to the running executable.
///
/// The portable (zip) packages ship the shim under its descriptive name (e.g.
/// `pylon-cabi-v1-windows-x86_64-pylon_7.3.0.27189.dll`), which the operating
/// system's library search does not find by itself. The caller is expected to
/// set [SHIM_ENV_VAR] to the returned path, unless the user already set it.
///
/// If the executable was started through a symbolic link, as a package manager
/// may install it, the shim is also looked for beside the file the link points
/// to (see [exe_dirs::dirs]).
pub fn find_bundled_shim() -> Option<std::path::PathBuf> {
    exe_dirs::dirs()
        .iter()
        .find_map(|dir| find_shim_in_dir(dir))
}

/// Find a file named like a shim library for this platform in `dir`.
///
/// Matches the plain name (`libpylon-cabi.so`, `pylon-cabi.dll`) and the
/// descriptive ones (`libpylon-cabi-v1-...so`, `pylon-cabi-v1-...dll`). If
/// several match, the first in name order is returned.
fn find_shim_in_dir(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
    let stem = format!("{DLL_PREFIX}pylon-cabi");
    let mut found: Vec<_> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                return false;
            };
            name.strip_prefix(&stem)
                .and_then(|rest| rest.strip_suffix(DLL_SUFFIX))
                .is_some_and(|middle| middle.is_empty() || middle.starts_with('-'))
        })
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    found.sort();
    if found.len() > 1 {
        tracing::warn!(
            "several Pylon shim libraries in {}, using {}",
            dir.display(),
            found[0].display()
        );
    }
    found.into_iter().next()
}

pub fn new_module() -> ci2::Result<WrappedModule> {
    Ok(WrappedModule {})
}

// This is just here for backwards compatibility. It doesn't do anything.
// pylon-shimload handles its own runtime and lifetimes.
pub struct PylonTerminateGuard {}

pub fn make_singleton_guard(
    _pylon_module: &dyn ci2::CameraModule<CameraType = WrappedCamera, Guard = PylonTerminateGuard>,
) -> ci2::Result<PylonTerminateGuard> {
    Ok(PylonTerminateGuard {})
}

impl<'a> ci2::CameraModule for &'a WrappedModule {
    type CameraType = WrappedCamera;
    type Guard = PylonTerminateGuard;

    fn name(self: &&'a WrappedModule) -> &'static str {
        "pylon"
    }
    fn camera_infos(self: &&'a WrappedModule) -> ci2::Result<Vec<Box<dyn ci2::CameraInfo>>> {
        let pylon_infos = pylon_shimload::enumerate_devices()
            .map_pylon_err()
            .context("enumerate_devices")?;
        let infos = pylon_infos
            .into_iter()
            .map(|info| {
                let serial = info.property_value("SerialNumber").unwrap();
                let model = info.property_value("ModelName").unwrap();
                let vendor = info.property_value("VendorName").unwrap();
                let name = to_name(&info);
                let pci = Box::new(PylonCameraInfo {
                    name,
                    serial,
                    model,
                    vendor,
                });
                let ci: Box<dyn ci2::CameraInfo> = pci; // explicitly perform type erasure
                ci
            })
            .collect();
        Ok(infos)
    }
    fn camera(self: &mut &'a WrappedModule, name: &str) -> ci2::Result<Self::CameraType> {
        WrappedCamera::new(name)
    }
    fn settings_file_extension(&self) -> &str {
        // See https://www.baslerweb.com/en/sales-support/knowledge-base/frequently-asked-questions/saving-camera-features-or-user-sets-as-file-on-hard-disk/588482/
        "pfs" // Pylon Feature Stream
    }
}

#[derive(Debug)]
struct PylonCameraInfo {
    name: String,
    serial: String,
    model: String,
    vendor: String,
}

impl ci2::CameraInfo for PylonCameraInfo {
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

#[derive(Clone)]
pub struct WrappedCamera {
    inner: Arc<Mutex<pylon_shimload::InstantCamera>>,
    store_fno: usize,
    name: String,
    serial: String,
    model: String,
    vendor: String,
    grab_result: Arc<Mutex<pylon_shimload::GrabResult>>,
    is_sfnc2: bool,
    pfs_cache: Arc<Mutex<PfsCache>>,
}

fn _test_camera_is_send() {
    // Compile-time test to ensure WrappedCamera implements Send trait.
    fn implements<T: Send>() {}
    implements::<WrappedCamera>();
}

impl WrappedCamera {
    fn new(name: &str) -> ci2::Result<Self> {
        let max_u64_as_usize: usize = u64::MAX.try_into().unwrap();
        assert_eq!(max_u64_as_usize, BAD_FNO);

        let devices = pylon_shimload::enumerate_devices().context("enumerate_devices")?;

        for device_info in devices.into_iter() {
            let this_name = to_name(&device_info);
            if this_name == name {
                let serial = device_info
                    .property_value("SerialNumber")
                    .context("getting serial")?;
                let model = device_info
                    .property_value("ModelName")
                    .context("getting model")?;
                let vendor = device_info
                    .property_value("VendorName")
                    .context("getting vendor")?;
                let store_fno = 0;

                let cam = pylon_shimload::create_device(&device_info).context("creating device")?;
                cam.open().context("opening camera")?;

                let is_sfnc2 = match cam
                    .node_map()
                    .map_pylon_err()?
                    .integer_node("DeviceSFNCVersionMajor")
                    .map_pylon_err()?
                    .value()
                {
                    Ok(major) => major >= 2,
                    Err(_) => false,
                };

                let set_max_transfer_size = match std::env::var_os("DISABLE_SET_MAX_TRANSFER_SIZE")
                {
                    Some(v) => &v == "0",
                    None => true,
                };

                if set_max_transfer_size {
                    // Set stream grabber MaxTransferSize. This is a
                    // Basler-specific quirk and so to avoid introducing a
                    // Basler-specific API, we do this always (unless the user
                    // sets the environment variable to disable it).

                    let mut node = cam
                        .stream_grabber_node_map()
                        .map_pylon_err()?
                        .integer_node("MaxTransferSize")
                        .map_pylon_err()?;

                    if let Ok(max_size) = node.max() {
                        // If this node exists, we want to set it. If we cannot
                        // open the node (because, e.g. the stream grabber is
                        // for GigE not USB3), don't bother.
                        node.set_value(max_size).map_pylon_err()?;
                        tracing::debug!(
                            "For camera {}, set stream grabber MaxTransferSize to {}",
                            name,
                            max_size
                        );

                        #[cfg(target_os = "linux")]
                        {
                            // This seems to be a USB camera, let's also check /sys/module/usbcore/parameters/usbfs_memory_mb
                            let fname = "/sys/module/usbcore/parameters/usbfs_memory_mb";
                            match std::fs::read_to_string(fname) {
                                Ok(usbfs_memory_mb) => {
                                    let usbfs_memory_mb: i64 =
                                        usbfs_memory_mb.trim().parse().unwrap();
                                    let desired_mb = 1000;
                                    if usbfs_memory_mb < desired_mb {
                                        tracing::warn!(
                                            "You seem to be using a USB3 camera on linux but the file \"{}\" \
                                        is set to only {}. For best performance, consider setting it to {}. \
                                        For more information, see \
                                        https://web.archive.org/web/20230318224225/https://www.baslerweb.com/en/sales-support/knowledge-base/frequently-asked-questions/how-can-i-set-the-usbfs-on-linux-or-linux-for-arm-to-prevent-image-losses-with-pylon-and-usb-cameras/29826/.",
                                            fname,
                                            usbfs_memory_mb,
                                            desired_mb
                                        );
                                    } else {
                                        tracing::debug!(
                                            "File \"{}\" indicates a value of {}.",
                                            fname,
                                            usbfs_memory_mb
                                        );
                                    }
                                }
                                Err(e) => {
                                    tracing::warn!(
                                        "Could not read {} to check USB subsystem memory due to error: {}",
                                        fname,
                                        e
                                    );
                                }
                            }

                            // While we are at it, let's check max number of open file descriptors.
                            // one greater than the maximum file descriptor number that can be opened by this process.
                            match rlimit::Resource::NOFILE.get() {
                                Ok((soft, _hard)) => {
                                    let desired = 4096;
                                    if soft < desired {
                                        tracing::warn!(
                                            "You seem to be using linux but you have only {} file descriptors available. \
                                        For best performance, set this to at least {}. See https://github.com/basler/pypylon/issues/80#issuecomment-461727225 \
                                        for more information. Hint: use 'ulimit -n 4096' to update.",
                                            soft,
                                            desired
                                        );
                                    }
                                }
                                Err(e) => {
                                    tracing::warn!(
                                        "Could not check max number of open file descriptors due to error: {}",
                                        e
                                    );
                                }
                            }
                        }
                    }
                }

                let pfs_cache = {
                    let node_map = cam.node_map().map_pylon_err()?;
                    let settings = node_map.save_to_string().map_pylon_err()?;
                    PfsCache::new_from_string(settings)?
                };
                let pfs_cache = Arc::new(Mutex::new(pfs_cache));

                let grab_result = Arc::new(Mutex::new(
                    pylon_shimload::GrabResult::new().map_pylon_err()?,
                ));
                return Ok(Self {
                    // pylon_auto_init: Arc::new(Mutex::new(pylon_shimload::Pylon::new())),
                    inner: Arc::new(Mutex::new(cam)),
                    name: name.to_string(),
                    store_fno,
                    serial,
                    model,
                    vendor,
                    grab_result,
                    is_sfnc2,
                    pfs_cache,
                });
            }
        }
        Err(Error::OtherError {
            msg: format!("requested camera '{}' was not found", name),
        }
        .into())
    }

    fn exposure_time_param_name(&self) -> &'static str {
        if self.is_sfnc2 {
            "ExposureTime"
        } else {
            "ExposureTimeRaw"
        }
    }

    fn acquisition_frame_rate_name(&self) -> &'static str {
        if self.is_sfnc2 {
            "AcquisitionFrameRate"
        } else {
            "AcquisitionFrameRateAbs"
        }
    }
}

impl ci2::CameraInfo for WrappedCamera {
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

impl ci2::Camera for WrappedCamera {
    // ----- start: weakly typed but easier to implement API -----

    // fn feature_access_query(&self, name: &str) -> ci2::Result<ci2::AccessQueryResult> {
    //     todo!();
    // }

    fn command_execute(&self, name: &str, verify: bool) -> ci2::Result<()> {
        let camera = self.inner.lock().unwrap();
        camera
            .node_map()
            .map_pylon_err()?
            .command_node(name)
            .map_pylon_err()?
            .execute(verify)
            .map_pylon_err()
    }

    fn feature_bool(&self, name: &str) -> ci2::Result<bool> {
        let camera = self.inner.lock().unwrap();
        camera
            .node_map()
            .map_pylon_err()?
            .boolean_node(name)
            .map_pylon_err()?
            .value()
            .map_pylon_err()
    }

    fn feature_bool_set(&self, name: &str, value: bool) -> ci2::Result<()> {
        let camera = self.inner.lock().unwrap();
        camera
            .node_map()
            .map_pylon_err()?
            .boolean_node(name)
            .map_pylon_err()?
            .set_value(value)
            .map_pylon_err()
    }

    fn feature_enum(&self, name: &str) -> ci2::Result<String> {
        let camera = self.inner.lock().unwrap();
        let node = camera
            .node_map()
            .map_pylon_err()?
            .enum_node(name)
            .map_pylon_err()?;
        node.value().map_pylon_err()
    }

    fn feature_enum_set(&self, name: &str, value: &str) -> ci2::Result<()> {
        let camera = self.inner.lock().unwrap();
        let mut node = camera
            .node_map()
            .map_pylon_err()?
            .enum_node(name)
            .map_pylon_err()?;
        node.set_value_pfs(&mut self.pfs_cache.lock().unwrap(), value)
            .map_pylon_err()
    }

    fn feature_float(&self, name: &str) -> ci2::Result<f64> {
        let camera = self.inner.lock().unwrap();
        camera
            .node_map()
            .map_pylon_err()?
            .float_node(name)
            .map_pylon_err()?
            .value()
            .map_pylon_err()
    }

    fn feature_float_set(&self, name: &str, value: f64) -> ci2::Result<()> {
        let camera = self.inner.lock().unwrap();
        camera
            .node_map()
            .map_pylon_err()?
            .float_node(name)
            .map_pylon_err()?
            .set_value(value)
            .map_pylon_err()
    }

    fn feature_int(&self, name: &str) -> ci2::Result<i64> {
        let camera = self.inner.lock().unwrap();
        camera
            .node_map()
            .map_pylon_err()?
            .integer_node(name)
            .map_pylon_err()?
            .value()
            .map_pylon_err()
    }

    fn feature_int_set(&self, name: &str, value: i64) -> ci2::Result<()> {
        let camera = self.inner.lock().unwrap();
        camera
            .node_map()
            .map_pylon_err()?
            .integer_node(name)
            .map_pylon_err()?
            .set_value(value)
            .map_pylon_err()
    }

    // ----- end: weakly typed but easier to implement API -----

    fn node_map_load(&self, settings: &str) -> ci2::Result<()> {
        // It seems that sometimes the Pylon PFS (Pylon Feature Stream) files
        // may have CRLF line endings but loading from a string only works with
        // LF line endings. So here we convert line endings to LF only.
        let settings_lf_only = settings.lines().collect::<Vec<_>>().join("\n");

        let camera = self.inner.lock().unwrap();
        camera
            .node_map()
            .map_pylon_err()?
            .load_from_string(settings_lf_only, true)
            .map_pylon_err()?;
        Ok(())
    }

    fn node_map_save(&self) -> ci2::Result<String> {
        // Ideally we would simply call camera.node_map().map_pylon_err()?.save_to_string() here,
        // but this requires stopping the camera. Instead we cache the node
        // values.
        Ok(self.pfs_cache.lock().unwrap().to_header_string())
    }

    /// Return the sensor width in pixels
    fn width(&self) -> ci2::Result<u32> {
        Ok(self
            .inner
            .lock()
            .unwrap()
            .node_map()
            .map_pylon_err()?
            .integer_node("Width")
            .map_pylon_err()?
            .value()
            .map_pylon_err()?
            .try_into()?)
    }
    /// Return the sensor height in pixels
    fn height(&self) -> ci2::Result<u32> {
        Ok(self
            .inner
            .lock()
            .unwrap()
            .node_map()
            .map_pylon_err()?
            .integer_node("Height")
            .map_pylon_err()?
            .value()
            .map_pylon_err()?
            .try_into()?)
    }

    // Settings: PixFmt ----------------------------
    fn pixel_format(&self) -> ci2::Result<formats::PixFmt> {
        let camera = self.inner.lock().unwrap();
        let pixel_format_node = camera
            .node_map()
            .map_pylon_err()?
            .enum_node("PixelFormat")
            .map_pylon_err()?;
        convert_to_pixel_format(pixel_format_node.value().map_pylon_err()?.as_ref())
    }
    fn possible_pixel_formats(&self) -> ci2::Result<Vec<formats::PixFmt>> {
        let camera = self.inner.lock().unwrap();
        let pixel_format_node = camera
            .node_map()
            .map_pylon_err()?
            .enum_node("PixelFormat")
            .map_pylon_err()?;
        // This version returns only the formats we know, silently dropping the unknowns.
        Ok(pixel_format_node
            .settable_values()
            .map_pylon_err()?
            .iter()
            .filter_map(|string_val| convert_to_pixel_format(string_val).ok())
            .collect::<Vec<formats::PixFmt>>())
        // This version returns only the formats we know, returning an error if an unknown is found.
        // Ok(pixel_format_node
        //     .settable_values()
        //     .map_pylon_err()?
        //     .iter()
        //     .map(|string_val| convert_to_pixel_format(string_val))
        //     .collect::<ci2::Result<Vec<formats::PixFmt>>>()?)
    }
    fn set_pixel_format(&mut self, pixel_format: formats::PixFmt) -> ci2::Result<()> {
        let camera = self.inner.lock().unwrap();
        let mut pixel_format_node = camera
            .node_map()
            .map_pylon_err()?
            .enum_node("PixelFormat")
            .map_pylon_err()?;
        // Pick whichever name this camera actually offers, since modern (ace2)
        // and legacy Basler cameras use different names for the same format.
        let available = pixel_format_node.settable_values().map_pylon_err()?;
        let s = choose_pixel_format_name(pixel_format, &available)?;
        pixel_format_node
            .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), s)
            .map_pylon_err()
    }

    // Settings: Exposure Time ----------------------------
    /// value given in microseconds
    fn exposure_time(&self) -> ci2::Result<f64> {
        let camera = self.inner.lock().unwrap();
        let name = self.exposure_time_param_name();
        if self.is_sfnc2 {
            camera
                .node_map()
                .map_pylon_err()?
                .float_node(name)
                .map_pylon_err()?
                .value()
                .map_pylon_err()
        } else {
            camera
                .node_map()
                .map_pylon_err()?
                .integer_node(name)
                .map_pylon_err()?
                .value()
                .map_pylon_err()
                .map(|x| x as f64)
        }
    }

    /// value given in microseconds
    fn exposure_time_range(&self) -> ci2::Result<(f64, f64)> {
        let camera = self.inner.lock().unwrap();
        let name = self.exposure_time_param_name();
        if self.is_sfnc2 {
            let node = camera
                .node_map()
                .map_pylon_err()?
                .float_node(name)
                .map_pylon_err()?;
            Ok((node.min().map_pylon_err()?, node.max().map_pylon_err()?))
        } else {
            let node = camera
                .node_map()
                .map_pylon_err()?
                .integer_node(name)
                .map_pylon_err()?;
            Ok((
                node.min().map_pylon_err()? as f64,
                node.max().map_pylon_err()? as f64,
            ))
        }
    }

    /// value given in microseconds
    fn set_exposure_time(&mut self, value: f64) -> ci2::Result<()> {
        let camera = self.inner.lock().unwrap();
        let name = self.exposure_time_param_name();
        if self.is_sfnc2 {
            camera
                .node_map()
                .map_pylon_err()?
                .float_node(name)
                .map_pylon_err()?
                .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), value)
                .map_pylon_err()
        } else {
            camera
                .node_map()
                .map_pylon_err()?
                .integer_node(name)
                .map_pylon_err()?
                .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), value.round() as i64)
                .map_pylon_err()
        }
    }

    // Settings: Exposure Time Auto Mode ----------------------------
    fn exposure_auto(&self) -> ci2::Result<AutoMode> {
        let camera = self.inner.lock().unwrap();
        let val = camera
            .node_map()
            .map_pylon_err()?
            .enum_node("ExposureAuto")
            .map_pylon_err()?
            .value()
            .map_pylon_err()?;
        str_to_auto_mode(val.as_ref())
    }
    fn set_exposure_auto(&mut self, value: AutoMode) -> ci2::Result<()> {
        let sval = mode_to_str(value);
        self.inner
            .lock()
            .unwrap()
            .node_map()
            .map_pylon_err()?
            .enum_node("ExposureAuto")
            .map_pylon_err()?
            .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), sval)
            .map_pylon_err()
    }

    // Settings: Gain ----------------------------
    /// value given in dB
    fn gain(&self) -> ci2::Result<f64> {
        let camera = self.inner.lock().unwrap();
        if self.is_sfnc2 {
            camera
                .node_map()
                .map_pylon_err()?
                .float_node("Gain")
                .map_pylon_err()?
                .value()
                .map_pylon_err()
        } else {
            let gain_raw = camera
                .node_map()
                .map_pylon_err()?
                .integer_node("GainRaw")
                .map_pylon_err()?
                .value()
                .map_pylon_err()?;

            let gain_db = gain_raw_to_db(gain_raw)?;
            // debug!("got gain raw {}, converted to db {}", gain_raw, gain_db);
            Ok(gain_db as f64)
        }
    }
    /// value given in dB
    fn gain_range(&self) -> ci2::Result<(f64, f64)> {
        let camera = self.inner.lock().unwrap();
        if self.is_sfnc2 {
            let gain_node = camera
                .node_map()
                .map_pylon_err()?
                .float_node("Gain")
                .map_pylon_err()?;
            Ok((
                gain_node.min().map_pylon_err()?,
                gain_node.max().map_pylon_err()?,
            ))
        } else {
            let gain_node = camera
                .node_map()
                .map_pylon_err()?
                .integer_node("GainRaw")
                .map_pylon_err()?;

            let gain_min = gain_node.min().map_pylon_err()?;
            let gain_max = gain_node.max().map_pylon_err()?;

            let gain_min_db = gain_raw_to_db(gain_min)?;
            let gain_max_db = gain_raw_to_db(gain_max)?;
            Ok((gain_min_db, gain_max_db))
        }
    }

    /// value given in dB
    fn set_gain(&mut self, gain_db: f64) -> ci2::Result<()> {
        let camera = self.inner.lock().unwrap();
        if self.is_sfnc2 {
            camera
                .node_map()
                .map_pylon_err()?
                .float_node("Gain")
                .map_pylon_err()?
                .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), gain_db)
                .map_pylon_err()?;
        } else {
            let gain_raw = gain_db_to_raw(gain_db)?;
            camera
                .node_map()
                .map_pylon_err()?
                .integer_node("GainRaw")
                .map_pylon_err()?
                .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), gain_raw)
                .map_pylon_err()?;
        }
        Ok(())
    }

    // Settings: Gain Auto Mode ----------------------------
    fn gain_auto(&self) -> ci2::Result<AutoMode> {
        let camera = self.inner.lock().unwrap();
        let val = camera
            .node_map()
            .map_pylon_err()?
            .enum_node("GainAuto")
            .map_pylon_err()?
            .value()
            .map_pylon_err()?;
        str_to_auto_mode(val.as_ref())
    }

    fn set_gain_auto(&mut self, value: AutoMode) -> ci2::Result<()> {
        let sval = mode_to_str(value);
        self.inner
            .lock()
            .unwrap()
            .node_map()
            .map_pylon_err()?
            .enum_node("GainAuto")
            .map_pylon_err()?
            .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), sval)
            .map_pylon_err()
    }

    // Settings: TriggerMode ----------------------------
    fn trigger_mode(&self) -> ci2::Result<TriggerMode> {
        let camera = self.inner.lock().unwrap();
        let val = camera
            .node_map()
            .map_pylon_err()?
            .enum_node("TriggerMode")
            .map_pylon_err()?
            .value()
            .map_pylon_err()?;
        match val.as_ref() {
            "Off" => Ok(ci2::TriggerMode::Off),
            "On" => Ok(ci2::TriggerMode::On),
            s => Err(ci2::Error::from(format!(
                "unexpected TriggerMode enum string: {}",
                s
            ))),
        }
    }
    fn set_trigger_mode(&mut self, value: TriggerMode) -> ci2::Result<()> {
        let sval = match value {
            ci2::TriggerMode::Off => "Off",
            ci2::TriggerMode::On => "On",
        };
        self.inner
            .lock()
            .unwrap()
            .node_map()
            .map_pylon_err()?
            .enum_node("TriggerMode")
            .map_pylon_err()?
            .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), sval)
            .map_pylon_err()
    }

    // Settings: AcquisitionFrameRateEnable ----------------------------
    fn acquisition_frame_rate_enable(&self) -> ci2::Result<bool> {
        self.inner
            .lock()
            .unwrap()
            .node_map()
            .map_pylon_err()?
            .boolean_node("AcquisitionFrameRateEnable")
            .map_pylon_err()?
            .value()
            .map_pylon_err()
    }
    fn set_acquisition_frame_rate_enable(&mut self, value: bool) -> ci2::Result<()> {
        self.inner
            .lock()
            .unwrap()
            .node_map()
            .map_pylon_err()?
            .boolean_node("AcquisitionFrameRateEnable")
            .map_pylon_err()?
            .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), value)
            .map_pylon_err()
    }

    // Settings: AcquisitionFrameRate ----------------------------
    fn acquisition_frame_rate(&self) -> ci2::Result<f64> {
        let camera = self.inner.lock().unwrap();
        let node = camera
            .node_map()
            .map_pylon_err()?
            .float_node(self.acquisition_frame_rate_name())
            .map_pylon_err()?;
        node.value().map_pylon_err()
    }
    fn acquisition_frame_rate_range(&self) -> ci2::Result<(f64, f64)> {
        let camera = self.inner.lock().unwrap();
        let node = camera
            .node_map()
            .map_pylon_err()?
            .float_node(self.acquisition_frame_rate_name())
            .map_pylon_err()?;
        Ok((node.min().map_pylon_err()?, node.max().map_pylon_err()?))
    }
    fn set_acquisition_frame_rate(&mut self, value: f64) -> ci2::Result<()> {
        self.inner
            .lock()
            .unwrap()
            .node_map()
            .map_pylon_err()?
            .float_node(self.acquisition_frame_rate_name())
            .map_pylon_err()?
            .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), value)
            .map_pylon_err()
    }

    // Settings: TriggerSelector ----------------------------
    fn trigger_selector(&self) -> ci2::Result<TriggerSelector> {
        let camera = self.inner.lock().unwrap();
        let val = camera
            .node_map()
            .map_pylon_err()?
            .enum_node("TriggerSelector")
            .map_pylon_err()?
            .value()
            .map_pylon_err()?;
        match val.as_ref() {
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
    fn set_trigger_selector(&mut self, value: TriggerSelector) -> ci2::Result<()> {
        let sval = match value {
            ci2::TriggerSelector::AcquisitionStart => "AcquisitionStart",
            ci2::TriggerSelector::FrameBurstStart => "FrameBurstStart",
            ci2::TriggerSelector::FrameStart => "FrameStart",
            ci2::TriggerSelector::ExposureActive => "ExposureActive",
            s => {
                return Err(ci2::Error::from(format!(
                    "unexpected TriggerSelector: {:?}",
                    s
                )));
            }
        };
        let camera = self.inner.lock().unwrap();
        camera
            .node_map()
            .map_pylon_err()?
            .enum_node("TriggerSelector")
            .map_pylon_err()?
            .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), sval)
            .map_pylon_err()
    }

    // Settings: AcquisitionMode ----------------------------
    fn acquisition_mode(&self) -> ci2::Result<AcquisitionMode> {
        let mode = self
            .inner
            .lock()
            .unwrap()
            .node_map()
            .map_pylon_err()?
            .enum_node("AcquisitionMode")
            .map_pylon_err()?
            .value()
            .map_pylon_err()?;
        Ok(match mode.as_ref() {
            "Continuous" => ci2::AcquisitionMode::Continuous,
            "SingleFrame" => ci2::AcquisitionMode::SingleFrame,
            "MultiFrame" => ci2::AcquisitionMode::MultiFrame,
            s => {
                return Err(ci2::Error::from(format!(
                    "unexpected AcquisitionMode: {:?}",
                    s
                )));
            }
        })
    }
    fn set_acquisition_mode(&mut self, value: ci2::AcquisitionMode) -> ci2::Result<()> {
        let sval = match value {
            ci2::AcquisitionMode::Continuous => "Continuous",
            ci2::AcquisitionMode::SingleFrame => "SingleFrame",
            ci2::AcquisitionMode::MultiFrame => "MultiFrame",
        };
        self.inner
            .lock()
            .unwrap()
            .node_map()
            .map_pylon_err()?
            .enum_node("AcquisitionMode")
            .map_pylon_err()?
            .set_value_pfs(&mut self.pfs_cache.lock().unwrap(), sval)
            .map_pylon_err()
    }

    // Acquisition ----------------------------
    fn acquisition_start(&mut self) -> ci2::Result<()> {
        self.inner
            .lock()
            .unwrap()
            .start_grabbing(&pylon_shimload::GrabOptions::default())
            .map_pylon_err()?;
        Ok(())
    }
    fn acquisition_stop(&mut self) -> ci2::Result<()> {
        self.inner.lock().unwrap().stop_grabbing().map_pylon_err()?;
        Ok(())
    }

    /// synchronous (blocking) frame acquisition
    fn next_frame(&mut self) -> ci2::Result<DynamicFrameWithInfo> {
        let pixel_format = self.pixel_format()?;

        let mut gr = self.grab_result.lock().unwrap();
        let cam = self.inner.lock().unwrap();

        // Wait for an image and then retrieve it. A timeout of 99999 ms is used.
        cam.retrieve_result(
            99999,
            &mut gr,
            pylon_shimload::TimeoutHandling::ThrowException,
        )
        .map_pylon_err()?;

        let now = jiff::Timestamp::now(); // earliest possible timestamp

        // Image grabbed successfully?
        if gr.grab_succeeded().map_pylon_err()? {
            let buffer = gr.buffer().map_pylon_err()?;
            let block_id = gr.block_id().map_pylon_err()?;

            let fno: usize = self.store_fno;
            self.store_fno += 1;

            let width = gr.width().map_pylon_err()?;
            let height = gr.height().map_pylon_err()?;
            let stride = gr.stride().map_pylon_err()?;
            let image_data = buffer.to_vec();
            // Pylon gives 0 if there is no time stamp, as with emulated cameras.
            let device_timestamp = Some(gr.time_stamp().map_pylon_err()?).filter(|t| *t != 0);
            // Pylon 26 also gives 0 for GigE cameras in chunk mode, although the
            // camera sends the time stamp. Do not continue without it.
            if device_timestamp.is_none() && chunk_mode_active(&cam) {
                return Err(ci2::Error::from(
                    "The images of the camera have no time stamp because its chunk mode \
                    is on. This happens with Pylon 26 and GigE cameras. Turn chunk mode \
                    off: set `ChunkModeActive` to 0 in the camera settings file.",
                ));
            }

            let backend_data = if device_timestamp.is_some() || block_id != u64::MAX {
                Some(Box::new(ci2_pylon_types::PylonExtra {
                    block_id,
                    device_timestamp,
                }) as Box<dyn ci2::BackendData>)
            } else {
                // This happens when the Basler driver emulates a camera. Don't
                // propagate these bad values further.
                None
            };

            let host_timing = HostTimingInfo { fno, datetime: now };
            let image = Arc::new(
                DynamicFrameOwned::from_buf(width, height, stride, image_data, pixel_format)
                    .unwrap(),
            );

            Ok(DynamicFrameWithInfo {
                image,
                host_timing,
                backend_data,
            })

        // println!("Gray value of first pixel: {}\n", image_buffer[0]);
        } else {
            self.store_fno += 1;

            Err(ci2::Error::SingleFrameError(format!(
                "Pylon Error {}: {}",
                gr.error_code().map_pylon_err()?,
                gr.error_description().map_pylon_err()?
            )))
        }
    }
}

/// Whether chunk mode is on. A camera without this feature does not have it on.
fn chunk_mode_active(cam: &pylon_shimload::InstantCamera) -> bool {
    cam.node_map()
        .and_then(|map| map.boolean_node("ChunkModeActive"))
        .and_then(|node| node.value())
        .unwrap_or(false)
}

pub fn convert_pixel_format(pixel_format: formats::PixFmt) -> ci2::Result<&'static str> {
    // Return the preferred (modern SFNC) name for each format. See
    // `pixel_format_name_candidates` for the full set of accepted names and
    // `choose_pixel_format_name` for how a camera-specific name is selected.
    Ok(pixel_format_name_candidates(pixel_format)?[0])
}

/// Returns the candidate Basler/pylon `PixelFormat` enum names for a given
/// [`formats::PixFmt`], in order of preference.
///
/// Some formats have more than one possible name across Basler camera
/// generations: modern SFNC 2.x cameras (e.g. Basler ace2) use `RGB8` and
/// `YCbCr422_8`, while older cameras (and the Pylon camera emulator) use the
/// legacy `RGB8Packed` / `YUV422Packed`. Callers should pick whichever
/// candidate the camera actually offers (see [`choose_pixel_format_name`]).
/// See strawlab/strand-braid#29.
fn pixel_format_name_candidates(pixel_format: formats::PixFmt) -> ci2::Result<Vec<&'static str>> {
    use formats::PixFmt::*;
    let pixfmt = match pixel_format {
        Mono8 => vec!["Mono8"],

        // MONO10 => "Mono10",
        // MONO10p => "Mono10p",
        // MONO12 => "Mono12",
        // MONO12p => "Mono12p",
        // MONO16 => "Mono16",
        // Modern SFNC name first, then legacy names. The exact spelling of the
        // legacy name varies (`RGB8Packed` on most Basler models and the Pylon
        // emulator; `RGB8packed` seen elsewhere), so list both.
        YUV422 => vec!["YCbCr422_8", "YUV422Packed", "YUV422packed"],
        RGB8 => vec!["RGB8", "RGB8Packed", "RGB8packed"],

        BayerGR8 => vec!["BayerGR8"],
        BayerRG8 => vec!["BayerRG8"],
        BayerBG8 => vec!["BayerBG8"],
        BayerGB8 => vec!["BayerGB8"],
        // e => {
        //     return Err(ci2::Error::from(format!("Unknown PixelFormat {:?}", e)));
        // }
        unknown => {
            return Err(ci2::Error::from(format!("Unsuppored PixFmt {}", unknown)));
        }
    };
    Ok(pixfmt)
}

/// Choose the pylon `PixelFormat` enum name to set for `pixel_format` given the
/// names the camera actually reports as settable.
///
/// This resolves the ambiguity between modern SFNC names (`RGB8`,
/// `YCbCr422_8`) and legacy names (`RGB8Packed`, `YUV422Packed`) by preferring
/// whichever candidate the camera offers. See strawlab/strand-braid#29.
fn choose_pixel_format_name(
    pixel_format: formats::PixFmt,
    available: &[String],
) -> ci2::Result<&'static str> {
    let candidates = pixel_format_name_candidates(pixel_format)?;
    candidates
        .iter()
        .copied()
        .find(|candidate| available.iter().any(|a| a == candidate))
        .ok_or_else(|| {
            ci2::Error::from(format!(
                "camera does not support pixel format {pixel_format} \
                 (tried {candidates:?}, camera offers {available:?})"
            ))
        })
}

pub fn convert_to_pixel_format(orig: &str) -> ci2::Result<formats::PixFmt> {
    use formats::PixFmt::*;
    let pixfmt = match orig {
        "Mono8" => Mono8,
        // "Mono10" => MONO10,
        // "Mono10p" => MONO10p,
        // "Mono12" => MONO12,
        // "Mono12p" => MONO12p,
        // "Mono16" => MONO16,
        // Accept both the legacy and modern SFNC names (Basler ace2 color
        // cameras report the modern names; the Pylon emulator and older models
        // report `RGB8Packed` / `YUV422Packed`). See strawlab/strand-braid#29.
        "YUV422packed" | "YUV422Packed" | "YCbCr422_8" => YUV422,
        "RGB8packed" | "RGB8Packed" | "RGB8" => RGB8,

        "BayerGR8" => BayerGR8,
        "BayerRG8" => BayerRG8,
        "BayerGB8" => BayerGB8,
        "BayerBG8" => BayerBG8,

        e => {
            return Err(ci2::Error::from(format!(
                "Unknown pixel format string: {:?}",
                e
            )));
        }
    };
    Ok(pixfmt)
}

fn gain_raw_to_db(raw: i64) -> ci2::Result<f64> {
    // TODO check name of camera model with "Gain Properties" table
    // in Basler Product Documentation to ensure this is correct for
    // this particular camera model.
    Ok(0.0359 * raw as f64)
}

fn gain_db_to_raw(db: f64) -> ci2::Result<i64> {
    // TODO check name of camera model with "Gain Properties" table
    // in Basler Product Documentation to ensure this is correct for
    // this particular camera model.
    Ok((db / 0.0359) as i64)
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

fn mode_to_str(value: AutoMode) -> &'static str {
    match value {
        ci2::AutoMode::Off => "Off",
        ci2::AutoMode::Once => "Once",
        ci2::AutoMode::Continuous => "Continuous",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Regression test for strawlab/strand-braid#29.
    //
    // Basler ace2 (ace 2) color cameras report and accept the modern SFNC
    // pixel-format names `RGB8` and `YCbCr422_8` instead of the legacy
    // `RGB8packed` / `YUV422packed` used by older Basler models. When these
    // modern names are not recognized, `possible_pixel_formats` silently drops
    // color formats and the ffmpeg/y4m recording fallback cannot be used on
    // such cameras.
    #[test]
    fn test_modern_pixel_format_names_recognized() {
        assert_eq!(
            convert_to_pixel_format("RGB8").unwrap(),
            formats::PixFmt::RGB8
        );
        assert_eq!(
            convert_to_pixel_format("YCbCr422_8").unwrap(),
            formats::PixFmt::YUV422
        );
    }

    fn names(vals: &[&str]) -> Vec<String> {
        vals.iter().map(|s| s.to_string()).collect()
    }

    // A modern (ace2) color camera only offers the modern SFNC names, so
    // setting RGB8 / YUV422 must resolve to those (not the legacy names that
    // ace2 cameras reject).
    #[test]
    fn test_choose_pixel_format_name_ace2() {
        let offered = names(&["Mono8", "BayerRG8", "RGB8", "YCbCr422_8"]);
        assert_eq!(
            choose_pixel_format_name(formats::PixFmt::RGB8, &offered).unwrap(),
            "RGB8"
        );
        assert_eq!(
            choose_pixel_format_name(formats::PixFmt::YUV422, &offered).unwrap(),
            "YCbCr422_8"
        );
    }

    // A legacy camera only offers the legacy names.
    #[test]
    fn test_choose_pixel_format_name_legacy() {
        let offered = names(&["Mono8", "BayerRG8", "RGB8packed", "YUV422packed"]);
        assert_eq!(
            choose_pixel_format_name(formats::PixFmt::RGB8, &offered).unwrap(),
            "RGB8packed"
        );
        assert_eq!(
            choose_pixel_format_name(formats::PixFmt::YUV422, &offered).unwrap(),
            "YUV422packed"
        );
    }

    // The Pylon camera emulator (PYLON_CAMEMU, used by the smoke tests) offers
    // the capital-P legacy name `RGB8Packed`. This is the exact set of names it
    // reports, and it must resolve to `RGB8`. Regression guard for the
    // convert_pixel_format bug that emitted only lowercase `RGB8packed`.
    #[test]
    fn test_choose_pixel_format_name_emulator() {
        let offered = names(&[
            "Mono8",
            "Mono10",
            "Mono12",
            "Mono16",
            "BGRA8Packed",
            "BGR8Packed",
            "RGB8Packed",
            "RGB16Packed",
            "BayerGR8",
            "BayerRG8",
            "BayerGB8",
            "BayerBG8",
        ]);
        assert_eq!(
            choose_pixel_format_name(formats::PixFmt::RGB8, &offered).unwrap(),
            "RGB8Packed"
        );
        assert_eq!(
            convert_to_pixel_format("RGB8Packed").unwrap(),
            formats::PixFmt::RGB8
        );
    }

    // If the camera offers none of the candidate names, we get an error rather
    // than blindly setting an unsupported value.
    #[test]
    fn test_choose_pixel_format_name_unsupported() {
        let offered = names(&["Mono8", "BayerRG8"]);
        assert!(choose_pixel_format_name(formats::PixFmt::RGB8, &offered).is_err());
    }

    // Every candidate name must round-trip back through
    // `convert_to_pixel_format` (guards against the old "RGB8Packed" typo).
    #[test]
    fn test_pixel_format_roundtrip() {
        for pixfmt in [
            formats::PixFmt::Mono8,
            formats::PixFmt::RGB8,
            formats::PixFmt::YUV422,
            formats::PixFmt::BayerGR8,
            formats::PixFmt::BayerRG8,
            formats::PixFmt::BayerGB8,
            formats::PixFmt::BayerBG8,
        ] {
            for name in pixel_format_name_candidates(pixfmt).unwrap() {
                assert_eq!(
                    convert_to_pixel_format(name).unwrap(),
                    pixfmt,
                    "round-trip failed for name {name:?}"
                );
            }
            // The public single-name accessor must also round-trip.
            assert_eq!(
                convert_to_pixel_format(convert_pixel_format(pixfmt).unwrap()).unwrap(),
                pixfmt
            );
        }
    }
}

#[cfg(test)]
mod shim_discovery_tests {
    use super::find_shim_in_dir;
    use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};

    fn touch(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, b"").unwrap();
        path
    }

    #[test]
    fn finds_descriptive_and_plain_names_only() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(find_shim_in_dir(dir.path()), None);

        // Near misses: wrong suffix, wrong stem, and a longer stem.
        touch(dir.path(), &format!("{DLL_PREFIX}pylon-cabi-v1.txt"));
        touch(dir.path(), &format!("{DLL_PREFIX}other-cabi{DLL_SUFFIX}"));
        touch(
            dir.path(),
            &format!("{DLL_PREFIX}pylon-cabinet{DLL_SUFFIX}"),
        );
        assert_eq!(find_shim_in_dir(dir.path()), None);

        let plain = touch(dir.path(), &format!("{DLL_PREFIX}pylon-cabi{DLL_SUFFIX}"));
        assert_eq!(find_shim_in_dir(dir.path()), Some(plain.clone()));

        // The descriptive name sorts first ('-' < '.'), so it wins.
        let descriptive = touch(
            dir.path(),
            &format!("{DLL_PREFIX}pylon-cabi-v1-os-arch-pylon_1.2.3.4{DLL_SUFFIX}"),
        );
        assert_eq!(find_shim_in_dir(dir.path()), Some(descriptive));
    }
}
