// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    cell::RefCell,
    error::Error,
    fmt::{self, Debug, Display, Formatter},
    net::{IpAddr, SocketAddr},
    rc::Rc,
};

use strand_cam_remote_control::CamArg;

use strand_cam_enum_iter::EnumIter;
use strand_led_box_comms::ToDevice as ToLedBoxDevice;

use console_error_panic_hook::set_once as set_panic_hook;
use gloo_events::EventListener;
use wasm_bindgen::prelude::*;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Event, EventSource, MessageEvent};

use yew::prelude::*;

use ads_webasm::components::{EnumToggle, VecToggle};

use strand_http_video_streaming_types::ToClient as FirehoseImageData;

use strand_cam_remote_control::{BitrateSelection, CodecSelection};
use strand_cam_storetype::{
    CallbackType, KalmanTrackingConfig, LedProgramConfig, StoreType as ServerState,
};

use yew_tincture::components::CheckboxLabel;

use strand_cam_remote_control::{RecordingFrameRate, TagFamily};
use strand_cam_types::AutoMode;

use flydra_feature_detector_types::ImPtDetectCfg;
use yew_tincture::components::{TypedInput, TypedInputStorage};

mod components;
use crate::components::AutoModeSelect;

use ads_webasm::components::{
    ConfigField, ConnectDevice, RangedValue, RecordingPathWidget, ReloadButton, Toggle,
};
use yew_tincture::components::Button;

use components::LedBoxControl;

use ads_webasm::components::VideoField;
use ads_webasm::video_data::VideoData;

const LAST_DETECTED_VALUE_LABEL: &str = "Last detected value: ";

enum Msg {
    NewImageFrame(FirehoseImageData),
    RenderedImage(strand_bui_backend_session_types::ConnectionKey),

    NewConnKey(String),
    NewServerState(Box<ServerState>),

    /// The server broadcast that it is shutting down.
    ServerQuit,

    FailedCallbackJsonDecode(String),
    DismissJsonDecodeError,

    DismissProcessingErrorModal,
    SetIgnoreAllFutureErrors(bool),

    /// Dismiss the "new version available" banner for the given version.
    DismissVersionUpdate(String),

    SetGainAuto(AutoMode),
    SetGainValue(f64),
    SetExposureAuto(AutoMode),
    SetExposureValue(f64),

    SetFrameRateLimitEnabled(bool),
    SetFrameRateLimit(f64),

    // only used when image-tracker crate used
    SetObjDetectionConfig(String),
    // only used when image-tracker crate used
    ToggleObjDetection(bool),
    // only used when image-tracker crate used
    ToggleObjDetectionSaveCsv(bool),
    // only used when image-tracker crate used
    ToggleCsvRecordingRate(RecordingFrameRate),

    ToggleTagFamily(TagFamily),
    ToggleAprilTagDetection(bool),
    ToggleAprilTagDetectionSaveCsv(bool),

    ToggleImOpsDetection(bool),
    SetImOpsDestination(SocketAddr),
    SetImOpsSource(IpAddr),
    SetImOpsCenterX(u32),
    SetImOpsCenterY(u32),
    SetImOpsTheshold(u8),

    CamArgSetKalmanTrackingConfig(String),
    CamArgSetLedProgramConfig(String),

    ToggleFmfSave(bool),
    ToggleFmfRecordingFrameRate(RecordingFrameRate),

    // only used when image-tracker crate used
    ToggleUfmfSave(bool),

    ToggleMp4Save(bool),
    ToggleMp4RecordingFrameRate(RecordingFrameRate),
    ToggleMp4Bitrate(BitrateSelection),
    ToggleMp4Codec(String),
    ToggleCudaDevice(String),

    // only used when image-tracker crate used
    TakeCurrentImageAsBackground,
    // only used when image-tracker crate used
    ClearBackground(f32),

    LedBoxControlEvent(ToLedBoxDevice),

    ToggleCheckerboardDetection(bool),
    ToggleCheckerboardDebug(bool),
    SetCheckerboardWidth(u32),
    SetCheckerboardHeight(u32),
    PerformCheckerboardCalibration,
    ClearCheckerboards,

    SetPostTriggerBufferSize(usize),
    PostTriggerMp4Recording,

    SendMessageFetchState(FetchState),
    RenderView,
    SetVideoFieldFullWindow(bool),
    DoQuit,
}

// -----------------------------------------------------------------------------

pub enum FetchState {
    Fetching,
    Success,
    Failed(FetchError),
}

// -----------------------------------------------------------------------------

/// Something wrong has occurred while fetching an external resource.
#[derive(Debug, Clone, PartialEq)]
pub struct FetchError {
    err: JsValue,
}
impl Display for FetchError {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        Debug::fmt(&self.err, f)
    }
}
impl Error for FetchError {}

impl From<JsValue> for FetchError {
    fn from(value: JsValue) -> Self {
        Self { err: value }
    }
}

// -----------------------------------------------------------------------------

struct Model {
    video_field_full_window: bool,
    conn_key: String,
    /// Whether the user has commanded Strand Camera to quit.
    user_quit: bool,

    video_data: Rc<RefCell<VideoData>>,

    server_state: Option<Box<ServerState>>,
    json_decode_err: Option<String>,
    html_page_title: Option<String>,
    es: EventSource,
    _listeners: Vec<EventListener>,

    csv_recording_rate: RecordingFrameRate,
    checkerboard_width: TypedInputStorage<u32>,
    checkerboard_height: TypedInputStorage<u32>,
    post_trigger_buffer_size_local: TypedInputStorage<usize>,

    im_ops_destination_local: TypedInputStorage<SocketAddr>,
    im_ops_source_local: TypedInputStorage<IpAddr>,
    im_ops_center_x: TypedInputStorage<u32>,
    im_ops_center_y: TypedInputStorage<u32>,
    im_ops_threshold: TypedInputStorage<u8>,

    ignore_all_future_frame_processing_errors: bool,

    /// The available version whose "new version" banner the user has dismissed.
    /// The banner reappears if the server later reports a different version.
    dismissed_update_version: Option<String>,
}

fn log_warn(msg: &str) {
    web_sys::console::warn_1(&JsValue::from_str(msg))
}

fn log_error(msg: &str) {
    web_sys::console::error_1(&JsValue::from_str(msg))
}

impl Component for Model {
    type Message = Msg;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let es = EventSource::new(strand_cam_storetype::STRAND_CAM_EVENTS_URL_PATH)
            .map_err(|js_value: JsValue| {
                let err: js_sys::Error = js_value.dyn_into().unwrap_throw();
                err
            })
            .unwrap_throw();
        let key_callback = ctx.link().callback(|ck: String| Msg::NewConnKey(ck));
        let data_callback =
            ctx.link()
                .callback(|bufstr: String| match serde_json::from_str(&bufstr) {
                    Ok(msg) => Msg::NewServerState(msg),
                    Err(e) => {
                        log_error(&format!("in data callback: {}", e));
                        Msg::FailedCallbackJsonDecode(format!("{}", e))
                    }
                });
        let stream_callback = ctx.link().callback(|bufstr: String| {
            match serde_json::from_str::<FirehoseImageData>(&bufstr) {
                Ok(image_result) => Msg::NewImageFrame(image_result),
                Err(e) => {
                    log_error(&format!("in stream callback: {}", e));
                    Msg::FailedCallbackJsonDecode(format!("{}", e))
                }
            }
        });

        let mut _listeners = Vec::new();
        _listeners.push(EventListener::new(
            &es,
            strand_cam_storetype::CONN_KEY_EVENT_NAME,
            move |event: &Event| {
                let event = event.dyn_ref::<MessageEvent>().unwrap_throw();
                let text = event.data().as_string().unwrap_throw();
                key_callback.emit(text);
            },
        ));

        _listeners.push(EventListener::new(
            &es,
            strand_cam_storetype::STRAND_CAM_EVENT_NAME,
            move |event: &Event| {
                let event = event.dyn_ref::<MessageEvent>().unwrap_throw();
                let text = event.data().as_string().unwrap_throw();
                data_callback.emit(text);
            },
        ));

        _listeners.push(EventListener::new(
            &es,
            strand_http_video_streaming_types::VIDEO_STREAM_EVENT_NAME,
            move |event: &Event| {
                let event = event.dyn_ref::<MessageEvent>().unwrap_throw();
                let text = event.data().as_string().unwrap_throw();
                stream_callback.emit(text);
            },
        ));

        let quit_callback = ctx.link().callback(|_| Msg::ServerQuit);
        _listeners.push(EventListener::new(
            &es,
            strand_cam_storetype::STRAND_CAM_QUIT_EVENT_NAME,
            move |_event: &Event| {
                quit_callback.emit(());
            },
        ));

        let link = ctx.link().clone();
        _listeners.push(EventListener::new(&es, "error", move |_event: &Event| {
            // Trigger a UI redraw on error, because we won't get any state
            // updates from the server which would otherwise cause a redraw.
            link.send_message(Msg::RenderView);
        }));

        Self {
            video_field_full_window: false,
            conn_key: "".to_string(), // placeholder
            user_quit: false,
            video_data: Rc::new(RefCell::new(VideoData::new(None))),
            server_state: None,
            json_decode_err: None,
            html_page_title: None,
            es,
            _listeners,
            csv_recording_rate: RecordingFrameRate::Unlimited,
            checkerboard_width: TypedInputStorage::empty(),
            checkerboard_height: TypedInputStorage::empty(),
            post_trigger_buffer_size_local: TypedInputStorage::empty(),

            im_ops_destination_local: TypedInputStorage::empty(),
            im_ops_source_local: TypedInputStorage::empty(),
            im_ops_center_x: TypedInputStorage::empty(),
            im_ops_center_y: TypedInputStorage::empty(),
            im_ops_threshold: TypedInputStorage::empty(),

            ignore_all_future_frame_processing_errors: false,
            dismissed_update_version: None,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            Msg::RenderView => {}
            Msg::SetVideoFieldFullWindow(val) => {
                self.video_field_full_window = val;
            }
            Msg::DoQuit => {
                let recording = self.server_state.as_ref().is_some_and(|shared| {
                    shared.is_recording_mp4.is_some()
                        || shared.is_recording_fmf.is_some()
                        || shared.is_recording_ufmf.is_some()
                        || shared.is_saving_im_pt_detect_csv.is_some()
                        || shared
                            .apriltag_state
                            .as_ref()
                            .is_some_and(|st| st.is_recording_csv.is_some())
                });
                let msg = if recording {
                    "Recording is in progress. Quitting will stop recording and \
                    close the files. Quit Strand Camera?"
                } else {
                    "Quit Strand Camera?"
                };
                let confirmed = gloo_utils::window()
                    .confirm_with_message(msg)
                    .unwrap_or(false);
                if !confirmed {
                    return false;
                }
                self.user_quit = true;
                self.send_cam_message(CamArg::DoQuit, ctx);
            }
            Msg::SendMessageFetchState(_fetch_state) => {
                return false;
            }
            Msg::NewImageFrame(in_msg) => {
                *self.video_data.borrow_mut() = VideoData::new(Some(in_msg));
            }
            Msg::RenderedImage(fci) => {
                self.send_message(CallbackType::FirehoseNotify(fci), ctx);
            }
            Msg::ServerQuit => {
                // The server is shutting down. Show the "has quit" screen (the
                // same as if this browser had pressed Quit) and close the event
                // stream so the browser stops trying to reconnect.
                self.user_quit = true;
                self.es.close();
            }
            Msg::NewConnKey(conn_key) => {
                self.conn_key = conn_key;
            }
            Msg::NewServerState(response) => {
                // Set the html page title once.
                if self.html_page_title.is_none() {
                    let strand_cam_name =
                        get_strand_cam_name(self.server_state.as_ref().map(AsRef::as_ref));
                    let title = format!("{} - {}", response.camera_name, strand_cam_name);
                    web_sys::window()
                        .unwrap()
                        .document()
                        .unwrap()
                        .set_title(&title);
                    self.html_page_title = Some(title);
                }

                // Do this only if user is not focused on field.
                self.checkerboard_width
                    .set_if_not_focused(response.checkerboard_data.width);
                self.checkerboard_height
                    .set_if_not_focused(response.checkerboard_data.height);

                self.post_trigger_buffer_size_local
                    .set_if_not_focused(response.post_trigger_buffer_size);

                // Left empty when imops is disabled, in which case the fields
                // they back are not rendered.
                if let Some(im_ops_state) = &response.im_ops_state {
                    self.im_ops_destination_local
                        .set_if_not_focused(im_ops_state.destination);

                    self.im_ops_source_local
                        .set_if_not_focused(im_ops_state.source);

                    self.im_ops_center_x
                        .set_if_not_focused(im_ops_state.center_x);

                    self.im_ops_center_y
                        .set_if_not_focused(im_ops_state.center_y);

                    self.im_ops_threshold
                        .set_if_not_focused(im_ops_state.threshold);
                }

                // Update our cache of the server state
                self.server_state = Some(response);
            }
            Msg::FailedCallbackJsonDecode(s) => {
                self.json_decode_err = Some(s);
            }
            Msg::DismissJsonDecodeError => {
                self.json_decode_err = None;
            }
            Msg::DismissProcessingErrorModal => {
                let limit_duration = if self.ignore_all_future_frame_processing_errors {
                    None
                } else {
                    Some(5)
                };
                self.send_cam_message(
                    CamArg::SetIngoreFutureFrameProcessingErrors(limit_duration),
                    ctx,
                );
                return false; // don't update DOM, do that on return
            }
            Msg::SetIgnoreAllFutureErrors(val) => {
                self.ignore_all_future_frame_processing_errors = val;
            }
            Msg::DismissVersionUpdate(version) => {
                self.dismissed_update_version = Some(version);
            }
            Msg::SetGainAuto(v) => {
                self.send_cam_message(CamArg::SetGainAuto(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::SetGainValue(v) => {
                self.send_cam_message(CamArg::SetGain(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::SetExposureAuto(v) => {
                self.send_cam_message(CamArg::SetExposureAuto(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::SetExposureValue(v) => {
                self.send_cam_message(CamArg::SetExposureTime(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::SetFrameRateLimitEnabled(v) => {
                self.send_cam_message(CamArg::SetFrameRateLimitEnabled(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::SetFrameRateLimit(v) => {
                self.send_cam_message(CamArg::SetFrameRateLimit(v), ctx);
                return false; // don't update DOM, do that on return
            }
            // only used when image-tracker crate used
            Msg::SetObjDetectionConfig(v) => {
                self.send_cam_message(CamArg::SetObjDetectionConfig(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::CamArgSetKalmanTrackingConfig(v) => {
                self.send_cam_message(CamArg::CamArgSetKalmanTrackingConfig(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::CamArgSetLedProgramConfig(v) => {
                self.send_cam_message(CamArg::CamArgSetLedProgramConfig(v), ctx);
                return false; // don't update DOM, do that on return
            }
            // only used when image-tracker crate used
            Msg::ToggleObjDetection(v) => {
                self.send_cam_message(CamArg::SetIsDoingObjDetection(v), ctx);
                return false; // don't update DOM, do that on return
            }
            // only used when image-tracker crate used
            Msg::ToggleObjDetectionSaveCsv(v) => {
                let cfg = if v {
                    strand_cam_remote_control::CsvSaveConfig::Saving(to_rate(
                        &self.csv_recording_rate,
                    ))
                } else {
                    strand_cam_remote_control::CsvSaveConfig::NotSaving
                };
                self.send_cam_message(CamArg::SetIsSavingObjDetectionCsv(cfg), ctx);
                return false; // don't update DOM, do that on return
            }
            // only used when image-tracker crate used
            Msg::ToggleCsvRecordingRate(v) => {
                self.csv_recording_rate = v;
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleTagFamily(v) => {
                self.send_cam_message(CamArg::ToggleAprilTagFamily(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleAprilTagDetection(v) => {
                self.send_cam_message(CamArg::ToggleAprilTagDetection(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleAprilTagDetectionSaveCsv(v) => {
                self.send_cam_message(CamArg::SetIsRecordingAprilTagCsv(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleImOpsDetection(v) => {
                self.send_cam_message(CamArg::ToggleImOpsDetection(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::SetImOpsDestination(v) => {
                self.send_cam_message(CamArg::SetImOpsDestination(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::SetImOpsSource(v) => {
                self.send_cam_message(CamArg::SetImOpsSource(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::SetImOpsCenterX(v) => {
                self.send_cam_message(CamArg::SetImOpsCenterX(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::SetImOpsCenterY(v) => {
                self.send_cam_message(CamArg::SetImOpsCenterY(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::SetImOpsTheshold(v) => {
                self.send_cam_message(CamArg::SetImOpsThreshold(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleFmfRecordingFrameRate(v) => {
                self.send_cam_message(CamArg::SetRecordingFps(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleMp4RecordingFrameRate(v) => {
                self.send_cam_message(CamArg::SetMp4MaxFramerate(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleMp4Bitrate(bitrate) => {
                self.send_cam_message(CamArg::SetMp4Bitrate(bitrate), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleMp4Codec(name) => {
                if let Some(ref shared) = self.server_state {
                    let available_codecs = shared.available_codecs();
                    let opt_idx = available_codecs.iter().position(|c| format!("{c}") == name);
                    if let Some(idx) = opt_idx {
                        let v = available_codecs[idx].clone();
                        self.send_cam_message(CamArg::SetMp4Codec(v), ctx);
                    }
                }
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleCudaDevice(v) => {
                self.send_cam_message(CamArg::SetMp4CudaDevice(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleFmfSave(v) => {
                self.send_cam_message(CamArg::SetIsRecordingFmf(v), ctx);
                return false; // don't update DOM, do that on return
            }
            // only used when image-tracker crate used
            Msg::ToggleUfmfSave(v) => {
                self.send_cam_message(CamArg::SetIsRecordingUfmf(v), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleMp4Save(v) => {
                self.send_cam_message(CamArg::SetIsRecordingMp4(v), ctx);
                return false; // don't update DOM, do that on return
            }
            // only used when image-tracker crate used
            Msg::TakeCurrentImageAsBackground => {
                self.send_message(CallbackType::TakeCurrentImageAsBackground, ctx);
                return false; // don't update DOM, do that on return
            }
            // only used when image-tracker crate used
            Msg::ClearBackground(value) => {
                self.send_message(CallbackType::ClearBackground(value), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::LedBoxControlEvent(command) => {
                self.send_message(CallbackType::ToLedBox(command), ctx);
                return false; // don't update DOM, do that on return
            }
            Msg::ToggleCheckerboardDetection(val) => {
                self.send_cam_message(CamArg::ToggleCheckerboardDetection(val), ctx);
                return false;
            }
            Msg::ToggleCheckerboardDebug(val) => {
                self.send_cam_message(CamArg::ToggleCheckerboardDebug(val), ctx);
                return false;
            }
            Msg::SetCheckerboardWidth(val) => {
                self.send_cam_message(CamArg::SetCheckerboardWidth(val), ctx);
                return false;
            }
            Msg::SetCheckerboardHeight(val) => {
                self.send_cam_message(CamArg::SetCheckerboardHeight(val), ctx);
                return false;
            }
            Msg::PerformCheckerboardCalibration => {
                self.send_cam_message(CamArg::PerformCheckerboardCalibration, ctx);
                return false;
            }
            Msg::ClearCheckerboards => {
                self.send_cam_message(CamArg::ClearCheckerboards, ctx);
                return false;
            }

            Msg::SetPostTriggerBufferSize(val) => {
                self.send_cam_message(CamArg::SetPostTriggerBufferSize(val), ctx);
                return false;
            }

            Msg::PostTriggerMp4Recording => {
                self.send_cam_message(CamArg::PostTrigger, ctx);
                return false; // don't update DOM, do that on return
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        if self.user_quit {
            // Show only the "has quit" screen. Rendering nothing else unmounts
            // the video field, stopping its keepalive interval which would
            // otherwise keep POSTing `FirehoseNotify` to the now-gone server.
            return self.disconnected_dialog();
        }
        if self.video_field_full_window {
            // alternate top-level view where only the video field is shown
            return self.view_video(ctx);
        }
        let strand_cam_name = get_strand_cam_name(self.server_state.as_ref().map(AsRef::as_ref));
        html! {
            <div>
                { self.version_update_banner(ctx) }
                <h1 style="text-align: center;">{strand_cam_name}<a href="https://strawlab.org/strand-cam/"><span class="infoCircle">{"ⓘ"}</span></a></h1>
                <img src="strand-camera-no-text.png" width="521" height="118" class="center logo-img" alt="Strand Camera logo"/>
                <div style="text-align: center;"><ConnectDevice /></div>
                { self.disconnected_dialog() }
                { self.frame_processing_error_dialog(ctx) }
                { self.led_box_failed() }
                <div class="wrapper">
                    { self.view_video(ctx) }
                    { self.view_decode_error(ctx) }
                    { self.view_led_box(ctx) }
                    { self.view_led_triggering(ctx) }
                    { self.view_mp4_recording_options(ctx) }
                    { self.view_post_trigger_options(ctx) }
                    { self.point_detection_ui(ctx) }
                    { self.apriltag_detection_ui(ctx) }
                    { self.im_ops_ui(ctx) }
                    { self.checkerboard_calibration_ui(ctx) }

                    <div class="wrap-collapsible">
                        <CheckboxLabel label="Camera Settings" initially_checked=true />
                        <div>
                            <p>{"Set values on the camera itself."}</p>
                        </div>
                        <div>
                            { self.view_gain(ctx) }
                            { self.view_exposure(ctx) }
                            { self.view_frame_rate_limit(ctx) }
                        </div>
                    </div>
                    { self.view_fmf_recording_options(ctx) }
                    { self.view_kalman_tracking(ctx) }
                </div>
                { self.view_quit(ctx) }
                <footer id="footer">
                {format!(
                    "Strand Camera version: {} (revision {})",
                    env!("CARGO_PKG_VERSION"),
                    env!("GIT_HASH")
                )}
                </footer>

            </div>
        }
    }
}

impl Model {
    fn send_message(&self, val: CallbackType, ctx: &Context<Self>) {
        ctx.link().send_future(async move {
            match post_message(&val).await {
                Ok(()) => Msg::SendMessageFetchState(FetchState::Success),
                Err(err) => Msg::SendMessageFetchState(FetchState::Failed(err)),
            }
        });
    }

    fn send_cam_message(&self, args: CamArg, ctx: &Context<Self>) {
        self.send_message(CallbackType::ToCamera(args), ctx);
    }

    fn view_decode_error(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref json_decode_err) = self.json_decode_err {
            html! {
                <div>
                    <p>{"Error decoding callback JSON from server: "}{json_decode_err}</p>
                    <p><Button title={"Dismiss"} onsignal={ctx.link().callback(|_| Msg::DismissJsonDecodeError)} /></p>
                </div>
            }
        } else {
            html! {}
        }
    }

    fn view_led_box(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state
            && let Some(ref device_state) = shared.led_box_device_state
        {
            return html! {
                <LedBoxControl
                    device_state={*device_state}
                    onsignal={ctx.link().callback(Msg::LedBoxControlEvent)}
                />
            };
        }
        html! {
            <div>{""}</div>
        }
    }

    fn view_video(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state {
            let title = format!("Live view - {}", shared.camera_name);
            html! {
                <VideoField title={title}
                    conn_key={self.conn_key.clone()}
                    video_data={self.video_data.clone()}
                    image_width={shared.image_width}
                    image_height={shared.image_height}
                    measured_fps={shared.measured_fps}
                    full_window={self.video_field_full_window}
                    on_rendered={ctx.link().callback(|im_data2| {
                        Msg::RenderedImage(im_data2)
                    })}
                    on_full_window={ctx.link().callback(|val| {
                        Msg::SetVideoFieldFullWindow(val)
                    })}
                />
            }
        } else {
            html! {
               <div>
                 { "" }
               </div>
            }
        }
    }

    fn disconnected_dialog(&self) -> Html {
        if self.user_quit {
            return html! {
                <div class="fullscreen-message">
                    <h1> { "Strand Camera has quit" } </h1>
                    <p>{ "You may close this page." }</p>
                </div>
            };
        }
        // 0: connecting, 1: open, 2: closed
        if self.es.ready_state() == 1 {
            html! {
               <div>
                 { "" }
               </div>
            }
        } else {
            html! {
                <div class="modal-container">
                    <h1> { "Web browser not connected to Strand Camera" } </h1>
                    <p>{ format!("Connection State: {:?}", self.es.ready_state()) }</p>
                    <p>{ "Please restart Strand Camera and " }<ReloadButton label="reload"/></p>
                </div>
            }
        }
    }

    fn view_quit(&self, ctx: &Context<Self>) -> Html {
        // When running under Braid, quitting a single camera would leave the
        // Braid system in a degraded state, so the quit button is only shown
        // when running standalone. (Braid's own UI has a quit button which
        // stops the whole system, including all cameras.)
        if let Some(ref shared) = self.server_state
            && !shared.is_braid
        {
            return html! {
                <div class="quit-section">
                    <Button title={"Quit Strand Camera"} onsignal={ctx.link().callback(|_| Msg::DoQuit)}/>
                </div>
            };
        }
        html! {}
    }

    fn version_update_banner(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state
            // Under Braid, the update notice is shown once in Braid's own UI
            // rather than repeated in every camera tile.
            && !shared.is_braid
            && let Some(ref update) = shared.version_update
            && self.dismissed_update_version.as_deref() != Some(update.available.as_str())
        {
            let available = update.available.clone();
            return html! {
                <div class="update-banner">
                    <span>
                        { format!("A new version of Strand Camera is available ({}). ", update.available) }
                        { &update.message }
                        { " " }
                        <a href={update.url.clone()} target="_blank" rel="noopener noreferrer">
                            { "Release notes and downloads" }
                        </a>
                    </span>
                    <Button
                        title={"Dismiss"}
                        onsignal={ctx.link().callback(move |_| Msg::DismissVersionUpdate(available.clone()))}
                    />
                </div>
            };
        }
        html! {}
    }

    fn frame_processing_error_dialog(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state
            && shared.had_frame_processing_error
        {
            return {
                html! {
                <div class="modal-container">
                    <h1> { "Error: frame processing too slow" } </h1>
                    <p>{"Processing of image frames is taking too long. Reduce the computational cost of image processing."}</p>
                    <p><Toggle
                            label={"Ignore all future errors"}
                            value={self.ignore_all_future_frame_processing_errors}
                            ontoggle={ctx.link().callback(|checked| {
                                Msg::SetIgnoreAllFutureErrors(checked)
                            })}
                        /></p>
                    <p><Button title={"Dismiss"} onsignal={ctx.link().callback(|_| Msg::DismissProcessingErrorModal)} /></p>
                </div>
                }
            };
        }
        html! {
            <div>
            </div>
        }
    }

    fn led_box_failed(&self) -> Html {
        let led_box_device_lost = if let Some(ref shared) = self.server_state {
            shared.led_box_device_lost
        } else {
            false
        };

        if !led_box_device_lost {
            html! {
               <div>
                 { "" }
               </div>
            }
        } else {
            html! {
                <div class="modal-container">
                    <h1>{"LED box disconnected"}</h1>
                    <p>{"Please reconnect and restart."}</p>
                </div>
            }
        }
    }

    fn view_mp4_recording_options(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state {
            let available_codecs = shared.available_codecs();

            let selected_codec = if available_codecs.contains(&shared.mp4_codec) {
                format!("{}", shared.mp4_codec)
            } else {
                log_warn(&format!(
                    "Could not find codec {:?} among available {:?}",
                    shared.mp4_codec, available_codecs,
                ));
                "".to_string()
            };

            // TODO: should we bother showing devices if only 1?
            let cuda_select_div = if shared.mp4_codec == CodecSelection::H264Nvenc
                && !shared.cuda_devices.is_empty()
            {
                let selected_cuda = if shared.mp4_cuda_device.as_str() != "" {
                    Some(shared.mp4_cuda_device.clone())
                } else {
                    None
                };
                html! {<div>
                    <h5>{"NVIDIA device to use for H264 encoding"}</h5>
                    <VecToggle<String>
                        values={shared.cuda_devices.clone()}
                        selected={selected_cuda}
                        onsignal={ctx.link().callback(Msg::ToggleCudaDevice)}
                    />
                </div>}
            } else {
                html! {<div></div>}
            };

            let bitrate_selection = match &shared.mp4_codec {
                CodecSelection::H264Nvenc => {
                    html! {
                        <div>
                        <h5>{"MP4 Bitrate"}</h5>
                        <EnumToggle<BitrateSelection>
                            value={shared.mp4_bitrate.clone()}
                            onsignal={ctx.link().callback(Msg::ToggleMp4Bitrate)}
                        />
                    </div>
                        }
                }
                _ => {
                    html! {
                        <div>
                            <h5>{"MP4 Bitrate"}</h5>
                            {"Bitrate selection not implemented with this codec."}
                        </div>
                    }
                }
            };

            html! {
                <div class="wrap-collapsible">
                    <CheckboxLabel label="MP4 Recording Options" initially_checked=true />
                    <div>
                        <p>{"Record video files."}</p>
                    </div>
                    <div>

                        <div>
                            <RecordingPathWidget
                                label={"Record MP4 file"}
                                value={shared.is_recording_mp4.clone()}
                                ontoggle={ctx.link().callback(|checked| {Msg::ToggleMp4Save(checked)})}
                                />
                        </div>
                        <div>
                            <h5>{"MP4 Max Framerate"}</h5>
                            <EnumToggle<RecordingFrameRate>
                                value={shared.mp4_max_framerate.clone()}
                                onsignal={ctx.link().callback(Msg::ToggleMp4RecordingFrameRate)}
                            />
                        </div>

                        <div>
                            <h5>{"MP4 Codec"}</h5>
                            <VecToggle<CodecSelection>
                                values={available_codecs}
                                selected={Some(selected_codec)}
                                onsignal={ctx.link().callback(Msg::ToggleMp4Codec)}
                            />
                        </div>

                        {bitrate_selection}

                        { cuda_select_div }

                    </div>
                </div>
            }
        } else {
            html! {
                <div></div>
            }
        }
    }

    fn view_post_trigger_options(&self, ctx: &Context<Self>) -> Html {
        html! {
            <div class="wrap-collapsible">
                <CheckboxLabel label="Post Triggering" initially_checked=true />
                <div>
                    <p>{"Acquire video into a large buffer. This enables 'going back in time' to trigger saving of images
                    that were acquired prior to the Post Trigger occurring."}</p>
                </div>
                <div>
                    <label>{"buffer size (number of frames) "}
                        <TypedInput<usize>
                            storage={self.post_trigger_buffer_size_local.clone()}
                            on_send_valid={ctx.link().callback(Msg::SetPostTriggerBufferSize)}
                            />
                    </label>

                    <Button title={"Post Trigger MP4 Recording"} onsignal={ctx.link().callback(|_| Msg::PostTriggerMp4Recording)}/>
                    {"(Initiates MP4 recording starting with buffered frames. MP4 recording must be manually stopped.)"}

                </div>
            </div>
        }
    }

    fn view_fmf_recording_options(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state {
            let ufmf_div = if shared.has_image_tracker_compiled {
                html! {
                    <div>
                    <RecordingPathWidget
                        label={"Record µFMF file"}
                        value={shared.is_recording_ufmf.clone()}
                        ontoggle={ctx.link().callback(|checked| {Msg::ToggleUfmfSave(checked)})}
                        />
                    </div>
                }
            } else {
                html! {}
            };

            html! {
                <div class="wrap-collapsible">
                    <CheckboxLabel label="FMF & µFMF Recording" initially_checked=false />
                    <div>
                        <p>{"Record special-purpose uncompressed video files."}</p>
                    </div>
                    <div>
                        { ufmf_div }
                        <div>
                            <RecordingPathWidget
                                label={"Record FMF file (warning: huge files)"}
                                value={shared.is_recording_fmf.clone()}
                                ontoggle={ctx.link().callback(|checked| {Msg::ToggleFmfSave(checked)})}
                                />
                        </div>
                        <div>
                            <h5>{"Record FMF Framerate"}</h5>
                            <EnumToggle<RecordingFrameRate>
                                value={shared.mp4_max_framerate.clone()}
                                onsignal={ctx.link().callback(Msg::ToggleFmfRecordingFrameRate)}
                            />
                        </div>
                    </div>
                </div>
            }
        } else {
            html! {
                <div></div>
            }
        }
    }

    fn apriltag_detection_ui(&self, ctx: &Context<Self>) -> Html {
        let no_tag_result = html! {
            <div>
            </div>
        };
        if let Some(ref shared) = self.server_state {
            if let Some(ref ts) = shared.apriltag_state {
                html! {
                    <div class="wrap-collapsible">

                        <CheckboxLabel label="AprilTag Detection" initially_checked=true />
                        <div>
                            <h5>{"Tag Family"}</h5>
                            <EnumToggle<TagFamily>
                                value={ts.april_family.clone()}
                                onsignal={ctx.link().callback(Msg::ToggleTagFamily)}
                            />
                        </div>
                        <div>

                            <div>
                                <Toggle
                                    label={"Enable detection"}
                                    value={ts.do_detection}
                                    ontoggle={ctx.link().callback(|checked| {Msg::ToggleAprilTagDetection(checked)})}
                                    />
                            </div>

                            <div>
                                <RecordingPathWidget
                                    label={"Record detections to CSV file"}
                                    value={ts.is_recording_csv.clone()}
                                    ontoggle={ctx.link().callback(|checked| {Msg::ToggleAprilTagDetectionSaveCsv(checked)})}
                                    />
                            </div>
                        </div>

                    </div>
                }
            } else {
                no_tag_result
            }
        } else {
            no_tag_result
        }
    }

    fn im_ops_ui(&self, ctx: &Context<Self>) -> Html {
        let empty = html! {
            <div>
            </div>
        };
        // No panel at all when the detector is disabled: its controls would
        // change nothing, and offering them invites the operator to conclude
        // that whatever detection they can see is this one.
        if let Some(im_ops_state) = self
            .server_state
            .as_ref()
            .and_then(|shared| shared.im_ops_state.as_ref())
        {
            html! {
                <div class="wrap-collapsible">
                    <CheckboxLabel label="ImOps Detection" initially_checked=false />
                    <div>
                        <p>{"⚠ This is an in-development, specialized low-latency detector which detects
                        a bright point in the image and transmits the pixel coordinates to a
                        defined network socket. ⚠"}</p>
                    </div>
                    <div>
                        <div>
                            <Toggle
                                label={"Enable detection"}
                                value={im_ops_state.do_detection}
                                ontoggle={ctx.link().callback(|checked| {Msg::ToggleImOpsDetection(checked)})}
                                />
                        </div>

                        <div>
                            <label>{"Destination (IP:Port)"}
                                <TypedInput<SocketAddr>
                                    storage={self.im_ops_destination_local.clone()}
                                    on_send_valid={ctx.link().callback(Msg::SetImOpsDestination)}
                                    />
                            </label>
                        </div>


                        <div>
                            <label>{"Source (IP)"}
                                <TypedInput<IpAddr>
                                    storage={self.im_ops_source_local.clone()}
                                    on_send_valid={ctx.link().callback(Msg::SetImOpsSource)}
                                    />
                            </label>
                        </div>


                        <div>
                            <label>{"Center X"}
                                <TypedInput<u32>
                                    storage={self.im_ops_center_x.clone()}
                                    on_send_valid={ctx.link().callback(Msg::SetImOpsCenterX)}
                                    />
                            </label>
                        </div>

                        <div>
                            <label>{"Center Y"}
                                <TypedInput<u32>
                                    storage={self.im_ops_center_y.clone()}
                                    on_send_valid={ctx.link().callback(Msg::SetImOpsCenterY)}
                                    />
                            </label>
                        </div>

                        <div>
                            <label>{"Threshold"}
                                <TypedInput<u8>
                                    storage={self.im_ops_threshold.clone()}
                                    on_send_valid={ctx.link().callback(Msg::SetImOpsTheshold)}
                                    />
                            </label>
                        </div>

                    </div>
                </div>
            }
        } else {
            empty
        }
    }

    fn point_detection_ui(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state
            && shared.has_image_tracker_compiled
        {
            let cfg_clone = shared.im_pt_detect_cfg.clone();
            return html! {
                <div class="wrap-collapsible">
                    <CheckboxLabel label="Object Detection" initially_checked=true />
                    <div>

                        <div>
                            <Toggle
                                label={"Enable object detection"}
                                value={shared.is_doing_object_detection}
                                ontoggle={ctx.link().callback(|checked| {Msg::ToggleObjDetection(checked)})}
                                />
                        </div>

                        <div>
                            <RecordingPathWidget
                                label={"Record CSV file"}
                                value={shared.is_saving_im_pt_detect_csv.clone()}
                                ontoggle={ctx.link().callback(|checked| {Msg::ToggleObjDetectionSaveCsv(checked)})}
                                />
                        </div>

                        <div>
                            <h5>{"CSV Max Rate"}</h5>
                            <EnumToggle<RecordingFrameRate>
                                value={self.csv_recording_rate.clone()}
                                onsignal={ctx.link().callback(Msg::ToggleCsvRecordingRate)}
                            />
                        </div>

                        <div>
                            <Toggle
                                label={"Update background model"}
                                value={shared.im_pt_detect_cfg.do_update_background_model}
                                ontoggle={ctx.link().callback(move |checked| {
                                    let mut cfg_clone2 = cfg_clone.clone();
                                    cfg_clone2.do_update_background_model = checked;
                                    let cfg_str = strand_yaml::to_string(&cfg_clone2).unwrap();
                                    Msg::SetObjDetectionConfig(cfg_str)
                                })}
                                />
                        </div>
                        <div>
                            <h5>{"Detailed configuration"}</h5>
                            <ConfigField<ImPtDetectCfg>
                                server_version={Some(shared.im_pt_detect_cfg.clone())}
                                rows={16}
                                onsignal={ctx.link().callback(|cfg| {Msg::SetObjDetectionConfig(cfg)})}
                                />
                            <div class="reset-background-btn">
                                <Button title={"Take Current Image As Background"} onsignal={ctx.link().callback(|_| Msg::TakeCurrentImageAsBackground)}/>
                                <Button title={"Set background to mid-gray"} onsignal={ctx.link().callback(|_| Msg::ClearBackground(127.0))}/>
                            </div>
                        </div>
                    </div>
                </div>
            };
        }
        html! {
            <div></div>
        }
    }

    fn checkerboard_calibration_ui(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state
            && shared.has_checkercal_compiled
        {
            let (ncs, disabled) = {
                let cdata = &shared.checkerboard_data;
                let ncs = format!("{}", cdata.num_checkerboards_collected);
                (ncs, cdata.num_checkerboards_collected == 0)
            };

            let is_active = true;

            // TODO: add UI for setting checkerboard width and height (num corners)

            let num_checkerboards_collected = format!("Number of checkerboards collected: {}", ncs);

            let checkerboard_debug = if let Some(debug) = &shared.checkerboard_save_debug {
                format!("Saving debug data to {}", debug)
            } else {
                "".to_string()
            };

            return html! {
                <div class="wrap-collapsible">
                    <CheckboxLabel label={"Checkerboard Calibration"} />
                    <div>
                        <p>{"This enables estimation of lens distortion parameters."}</p>
                    </div>
                    <div>

                        <Toggle
                            label={"Enable checkerboard calibration"}
                            value={shared.checkerboard_data.enabled}
                            ontoggle={ctx.link().callback(|checked| {Msg::ToggleCheckerboardDetection(checked)})}
                            />

                        <Toggle
                            label={"Save debug information"}
                            value={shared.checkerboard_save_debug.is_some()}
                            ontoggle={ctx.link().callback(|checked| {Msg::ToggleCheckerboardDebug(checked)})}
                            />

                        <div>{checkerboard_debug}</div>

                        <h2>{"Input: Checkerboard Size"}</h2>
                        <p>{"Enter the size of your checkerboard in number of inner corners (e.g. 7 x 7 for a standard chessboard)."}</p>
                        <label>{"width"}
                            <TypedInput<u32>
                                storage={self.checkerboard_width.clone()}
                                on_send_valid={ctx.link().callback(Msg::SetCheckerboardWidth)}
                                />
                        </label>
                        <label>{"height"}
                            <TypedInput<u32>
                                storage={self.checkerboard_height.clone()}
                                on_send_valid={ctx.link().callback(Msg::SetCheckerboardHeight)}
                                />
                        </label>

                        <h2>{"Action: Perform Calibration"}</h2>

                        <div>
                            {num_checkerboards_collected}
                        </div>

                        <Button
                            title={"Clear Checkerboards"}
                            onsignal={ctx.link().callback(move |_| Msg::ClearCheckerboards)}
                            />

                        <Button
                            title={"Perform and Save Calibration"}
                            disabled={disabled}
                            is_active={is_active}
                            onsignal={ctx.link().callback(move |_| Msg::PerformCheckerboardCalibration)}
                            />

                    </div>
                </div>
            };
        }
        html! {
            <div></div>
        }
    }

    fn view_kalman_tracking(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state
            && shared.has_flydratrax_compiled
        {
            return html! {
                <div class="wrap-collapsible">
                    <CheckboxLabel label="Kalman tracking" initially_checked=false />
                    <div>
                        <div>
                            <h5>{"Kalman tracking configuration"}</h5>
                            <ConfigField<KalmanTrackingConfig>
                                server_version={Some(shared.kalman_tracking_config.clone())}
                                rows=5
                                onsignal={ctx.link().callback(|cfg| {Msg::CamArgSetKalmanTrackingConfig(cfg)})}
                                />
                        </div>
                    </div>
                </div>
            };
        }
        html! {
            <div></div>
        }
    }

    fn view_led_triggering(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state
            && shared.has_flydratrax_compiled
        {
            return html! {
                <div class="wrap-collapsible">
                    <CheckboxLabel label="Online LED triggering" initially_checked=false />

                        <div>
                            <h5>{"Led program configuration"}</h5>
                            <ConfigField<LedProgramConfig>
                                server_version={Some(shared.led_program_config.clone())}
                                rows=7
                                onsignal={ctx.link().callback(|cfg| {Msg::CamArgSetLedProgramConfig(cfg)})}
                                />
                        </div>
                </div>
            };
        }
        html! {
            <div></div>
        }
    }

    fn view_gain(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state
            && let Some(gain_auto) = shared.gain_auto
        {
            return html! {
                <div class={classes!("gain-main","cam-range-main")}>
                    <h3>{ "Gain" }</h3>
                    <div class="cam-range-inner">
                        <AutoModeSelect mode={gain_auto} onsignal={ctx.link().callback(|g| {Msg::SetGainAuto(g)})} />
                        <RangedValue
                            unit={shared.gain.unit.clone()}
                            min={shared.gain.min as f32}
                            max={shared.gain.max as f32}
                            current={shared.gain.current as f32}
                            current_value_label={LAST_DETECTED_VALUE_LABEL}
                            placeholder={shared.gain.name.clone()}
                            onsignal={ctx.link().callback(|v| {Msg::SetGainValue(v as f64)})}
                            />
                    </div>
                </div>
            };
        }
        html! {
            <div></div>
        }
    }

    fn view_exposure(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state
            && let Some(exposure_auto) = shared.exposure_auto
        {
            return html! {
                <div class={classes!("exposure-main","cam-range-main")}>
                    <h3>{ "Exposure Time" }</h3>
                    <div class="cam-range-inner">
                        <AutoModeSelect mode={exposure_auto} onsignal={ctx.link().callback(|g| {Msg::SetExposureAuto(g)}) }/>
                        <RangedValue
                            unit={shared.exposure_time.unit.clone()}
                            min={shared.exposure_time.min as f32}
                            max={shared.exposure_time.max as f32}
                            current={shared.exposure_time.current as f32}
                            current_value_label={LAST_DETECTED_VALUE_LABEL}
                            placeholder={shared.exposure_time.name.clone()}
                            onsignal={ctx.link().callback(|v| {Msg::SetExposureValue(v as f64)})}
                            />
                    </div>
                </div>
            };
        }
        html! {
            <div></div>
        }
    }

    fn view_frame_rate_limit(&self, ctx: &Context<Self>) -> Html {
        if let Some(ref shared) = self.server_state {
            if let Some(ref frl) = shared.frame_rate_limit {
                html! {
                    <div class={classes!("frame-rate-main","cam-range-main")}>
                        <h3>{ "Maximum Frame Rate" }</h3>
                            <div class="auto-mode-container">
                                <div class="auto-mode-label">
                                    {"Limit Frame Rate: "}
                                </div>
                                <div class="auto-mode-buttons">
                                    <EnumToggle<bool>
                                        value={shared.frame_rate_limit_enabled}
                                        onsignal={ctx.link().callback(Msg::SetFrameRateLimitEnabled)}
                                    />
                                </div>
                            </div>
                        <div class="cam-range-inner">
                            <RangedValue
                                unit={frl.unit.clone()}
                                min={frl.min as f32}
                                max={frl.max as f32}
                                current={frl.current as f32}
                                current_value_label={LAST_DETECTED_VALUE_LABEL}
                                placeholder={frl.name.clone()}
                                onsignal={ctx.link().callback(|v| {Msg::SetFrameRateLimit(v as f64)})}
                                />
                        </div>
                    </div>
                }
            } else {
                html! {
                    <div></div>
                }
            }
        } else {
            html! {
                <div></div>
            }
        }
    }
}

fn to_rate(rate_enum: &RecordingFrameRate) -> Option<f32> {
    match rate_enum {
        RecordingFrameRate::Fps1 => Some(1.0),
        RecordingFrameRate::Fps2 => Some(2.0),
        RecordingFrameRate::Fps5 => Some(5.0),
        RecordingFrameRate::Fps10 => Some(10.0),
        RecordingFrameRate::Fps20 => Some(20.0),
        RecordingFrameRate::Fps25 => Some(25.0),
        RecordingFrameRate::Fps30 => Some(30.0),
        RecordingFrameRate::Fps40 => Some(40.0),
        RecordingFrameRate::Fps50 => Some(50.0),
        RecordingFrameRate::Fps60 => Some(60.0),
        RecordingFrameRate::Fps100 => Some(100.0),
        RecordingFrameRate::Unlimited => None,
    }
}

// -----------------------------------------------------------------------------

async fn post_message(msg: &CallbackType) -> Result<(), FetchError> {
    use web_sys::{Request, RequestInit, Response};
    let opts = RequestInit::new();
    opts.set_method("POST");
    opts.set_cache(web_sys::RequestCache::NoStore);
    let buf = serde_json::to_string(&msg).unwrap_throw();
    opts.set_body(&JsValue::from_str(&buf));
    let headers = web_sys::Headers::new().unwrap_throw();
    headers
        .append("Content-Type", "application/json")
        .unwrap_throw();
    opts.set_headers(&headers);

    let url = "callback";
    let request = Request::new_with_str_and_init(url, &opts)?;

    let window = gloo_utils::window();
    let resp_value = JsFuture::from(window.fetch_with_request(&request)).await?;
    let resp: Response = resp_value.dyn_into().unwrap_throw();

    let text = JsFuture::from(resp.text()?).await?;
    let _text_string = text.as_string().unwrap_throw();
    Ok(())
}

// -----------------------------------------------------------------------------

fn get_strand_cam_name(server_state: Option<&ServerState>) -> &'static str {
    if server_state.map(|x| x.is_braid).unwrap_or(false) {
        "Braid - Strand Cam "
    } else {
        "Strand Cam "
    }
}

// -------

trait HasAvail {
    fn available_codecs(&self) -> Vec<CodecSelection>;
}

impl HasAvail for ServerState {
    fn available_codecs(&self) -> Vec<CodecSelection> {
        codec_choices(
            !self.cuda_devices.is_empty() && self.is_nvenc_functioning,
            self.is_ffmpeg_nvenc_functioning,
            self.is_videotoolbox_functioning,
        )
    }
}

fn codec_choices(direct_nvenc: bool, ffmpeg: bool, videotoolbox: bool) -> Vec<CodecSelection> {
    CodecSelection::variants()
        .into_iter()
        .filter(|codec| {
            // FFmpeg loads its own NVENC support independently of our SDK bindings.
            if *codec == CodecSelection::H264Nvenc {
                return direct_nvenc;
            }
            (!codec.requires("nvenc") || ffmpeg)
                && (!codec.requires("videotoolbox") || videotoolbox)
        })
        .collect()
}

#[test]
fn direct_and_ffmpeg_nvenc_are_independent() {
    for direct in [true, false] {
        for ffmpeg in [true, false] {
            let choices = codec_choices(direct, ffmpeg, false);
            assert_eq!(choices.contains(&CodecSelection::H264Nvenc), direct);
            assert_eq!(
                choices
                    .iter()
                    .any(|codec| matches!(codec, CodecSelection::Ffmpeg(args)
                if args.codec.as_deref() == Some("h264_nvenc"))),
                ffmpeg
            );
        }
    }
}

// #[wasm_bindgen(start)]
// pub fn run_app() {
//     wasm_logger::init(wasm_logger::Config::default());
//     yew::Renderer::<Model>::new().render();
// }

fn main() -> Result<(), JsValue> {
    set_panic_hook();
    wasm_logger::init(wasm_logger::Config::default());

    yew::Renderer::<Model>::new().render();
    Ok(())
}
