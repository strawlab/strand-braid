// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use eyre::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A wrapper newtype indicating the inner type has been validated.
pub struct Valid<T>(T);

impl<T> Valid<T> {
    /// Return a reference to the validated inner type.
    pub fn valid(&self) -> &T {
        &self.0
    }
}

pub trait Validate {
    /// Validate the configuration.
    ///
    /// If `basedir` is not `None`, it specifies the directory in which relative
    /// filenames are searched.
    fn validate<P: AsRef<Path>>(self, basedir: Option<P>) -> Result<Valid<Self>>
    where
        Self: Sized;
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, tag = "type")]
pub enum OutputConfig {
    #[serde(rename = "video")]
    Video(VideoOutputConfig),
    #[serde(rename = "debug_txt")]
    DebugTxt(DebugOutputConfig),
    #[serde(rename = "braidz")]
    Braidz(BraidzOutputConfig),
}

impl Default for OutputConfig {
    fn default() -> Self {
        OutputConfig::Video(Default::default())
    }
}

impl Validate for OutputConfig {
    fn validate<P: AsRef<Path>>(self, basedir: Option<P>) -> Result<Valid<Self>> {
        match self {
            OutputConfig::Video(v) => Ok(Valid(OutputConfig::Video(v.validate(basedir)?.0))),
            OutputConfig::DebugTxt(d) => Ok(Valid(OutputConfig::DebugTxt(d.validate(basedir)?.0))),
            OutputConfig::Braidz(b) => Ok(Valid(OutputConfig::Braidz(b.validate(basedir)?.0))),
        }
    }
}

impl OutputConfig {
    pub fn filename(&self) -> &str {
        match self {
            OutputConfig::Video(v) => &v.filename,
            OutputConfig::DebugTxt(d) => &d.filename,
            OutputConfig::Braidz(b) => &b.filename,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BraidzOutputConfig {
    /// The filename of the output desired.
    pub filename: String,
}

impl Default for BraidzOutputConfig {
    fn default() -> Self {
        Self {
            filename: "output.braidz".to_string(),
        }
    }
}

impl Validate for BraidzOutputConfig {
    fn validate<P: AsRef<Path>>(self, basedir: Option<P>) -> Result<Valid<Self>> {
        // Validate `filename`
        let filename = base_join_inner(self.filename, basedir)?;
        Ok(Valid(Self { filename }))
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ProcessingConfig {
    pub feature_detection_method: FeatureDetectionMethod,
    pub camera_calibration_source: CameraCalibrationSource,
    pub tracking_parameters_source: TrackingParametersSource,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, tag = "type")]
#[derive(Default)]
pub enum FeatureDetectionMethod {
    #[serde(rename = "copy")]
    #[default]
    CopyExisting,
    // #[serde(rename = "bright-point")]
    // BrightPoint(BrightPointOptions),
    #[serde(rename = "flydra")]
    Flydra(std::collections::BTreeMap<String, flydra_feature_detector::ImPtDetectCfg>),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, tag = "type")]
#[derive(Default)]
pub enum CameraCalibrationSource {
    #[serde(rename = "none")]
    #[default]
    None,
    #[serde(rename = "copy")]
    CopyExisting,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, tag = "type")]
#[derive(Default)]
pub enum TrackingParametersSource {
    #[serde(rename = "copy")]
    CopyExisting,
    #[serde(rename = "default")]
    #[default]
    Default,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DebugOutputConfig {
    /// The filename of the output desired.
    pub filename: String,
}

impl Validate for DebugOutputConfig {
    fn validate<P: AsRef<Path>>(self, basedir: Option<P>) -> Result<Valid<Self>> {
        let filename = base_join_inner(self.filename, basedir)?;
        Ok(Valid(Self { filename }))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VideoOutputConfig {
    /// The filename of the output desired.
    pub filename: String,
    /// If the output type is "mp4", the options for the emitted MP4 file.
    #[serde(default)]
    pub video_options: Box<VideoOutputOptions>,
}

impl Validate for VideoOutputConfig {
    /// Validate the configuration.
    ///
    /// If `basedir` is not `None`, it specifies the directory for relative
    /// filenames.
    fn validate<P: AsRef<Path>>(self, basedir: Option<P>) -> Result<Valid<Self>> {
        // Validate `filename`
        let filename = base_join_inner(self.filename, basedir.as_ref())?;
        let mut video_options = Box::new(self.video_options.validate()?.0);
        if let Some(panel) = &mut video_options.arena {
            panel.stl = base_join_inner(std::mem::take(&mut panel.stl), basedir)?;
        }
        Ok(Valid(Self {
            filename,
            video_options,
        }))
    }
}

impl Default for VideoOutputConfig {
    fn default() -> Self {
        Self {
            filename: "output.mp4".to_string(),
            video_options: Box::default(),
        }
    }
}

pub const VALID_VIDEO_SOURCES: &[&str] = &[".fmf", ".fmf.gz", ".mkv", ".mp4", ".h264"];

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub enum VideoCodecConfig {
    #[default]
    #[serde(rename = "ffmpeg")]
    Ffmpeg,
    #[serde(rename = "openh264")]
    OpenH264,
    #[serde(rename = "lessavc")]
    LessAvc,
}

/// Orthographic view of an STL in the same coordinate system as the calibration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ArenaOptions {
    pub stl: String,
    /// Metres per model unit.
    pub scale: Option<f64>,
    /// Translation in metres after scaling.
    #[serde(default)]
    pub offset: [f64; 3],
    #[serde(default)]
    pub trail_frames: usize,
    /// Direction of the orthographic view, in degrees, as a rotation about
    /// the Z axis of the calibration. At 0 the view looks along +Y with +X
    /// pointing right in the image. Positive values turn the view
    /// counterclockwise as seen from +Z.
    #[serde(default = "default_view_azimuth_degrees")]
    pub view_azimuth_degrees: f64,
    /// Angle in degrees by which the view looks down on the XY plane: 0 is a
    /// side view with +Z pointing up in the image and 90 looks along -Z.
    #[serde(default = "default_view_elevation_degrees")]
    pub view_elevation_degrees: f64,
    /// Length in metres of the scale bar.
    #[serde(default = "default_scale_bar_length")]
    pub scale_bar_length: f64,
    /// Draw calibrated cameras and their truncated fields of view.
    #[serde(default, skip_serializing_if = "is_default")]
    pub show_cameras: bool,
    /// Length in metres of the frustum drawn for each camera, measured along
    /// its optical axis.
    #[serde(default = "default_camera_frustum_depth")]
    pub camera_frustum_depth: f64,
    /// Connect contributing camera centers to the estimated 3D object position.
    #[serde(default, skip_serializing_if = "is_default")]
    pub show_rays_to_3d_object: bool,
    /// Optional single line of text near the bottom of the arena panel.
    pub legend: Option<String>,
}

// The default view was chosen for the flight tunnel of the example gallery.
fn default_view_azimuth_degrees() -> f64 {
    (std::f64::consts::PI + 0.32).to_degrees()
}

fn default_view_elevation_degrees() -> f64 {
    0.42_f64.to_degrees()
}

fn default_scale_bar_length() -> f64 {
    0.1
}

fn default_camera_frustum_depth() -> f64 {
    0.15
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub struct VideoOutputOptions {
    /// Keep a camera's last image, overlays and label together across gaps.
    #[serde(default, skip_serializing_if = "is_default")]
    pub hold_last_frame: bool,
    /// Restrict Kalman overlays and arena tracks to these IDs, in palette order.
    pub object_ids: Option<Vec<u32>>,
    /// CSS stroke colors, cycled by object ID or index in object_ids.
    #[serde(default, skip_serializing_if = "is_default")]
    pub object_colors: Vec<String>,
    /// Crop every camera to [left, top, width, height] in source pixels.
    pub crop: Option<[u32; 4]>,
    /// Maximum number of camera panels per row.
    pub columns: Option<usize>,
    /// Pixel width of the entire movie, preserving aspect ratio.
    pub output_width: Option<u32>,
    pub arena: Option<ArenaOptions>,
    /// The codec to use when encoding video.
    #[serde(default)]
    pub codec: VideoCodecConfig,
    /// Optional H.264 encoder passed to FFmpeg as `-c:v`.
    pub ffmpeg_codec: Option<String>,
    /// The space surrounding each image in the composite view.
    ///
    /// The default value of `None` will resolve to
    /// [`crate::DEFAULT_COMPOSITE_MARGIN_PIXELS`].
    pub composite_margin_pixels: Option<usize>,
    /// The multiplier by which time is slowed down in the output video.
    ///
    /// A value of 10.0 means the output will be slowed by tenfold. The default
    /// value of `None` render 1:1 at realtime.
    pub time_dilation_factor: Option<f32>,
    /// The radius of the circle to overlay when drawing braidz 2D features.
    ///
    /// The default value of `None` will resolve to
    /// [`crate::DEFAULT_FEATURE_RADIUS`].
    pub feature_radius: Option<String>,
    /// The radius of the circle to overlay when drawing reprojected points.
    ///
    /// The default value of `None` will resolve to
    /// [`crate::DEFAULT_REPROJECTED_RADIUS`].
    pub reprojected_radius: Option<String>,
    /// The SVG style string of the point to overlay when drawing braidz 2D features.
    ///
    /// The default value of `None` will resolve to [`crate::DEFAULT_FEATURE_STYLE`].
    pub feature_style: Option<String>,

    /// The SVG style string of the point to overlay when drawing reprojected 3D points.
    ///
    /// The default value of `None` will resolve to [`crate::DEFAULT_REPROJECTED_STYLE`].
    pub reprojected_style: Option<String>,
    /// The SVG style string of the camera text.
    ///
    /// The default value of `None` will resolve to [`crate::DEFAULT_CAMERA_TEXT_STYLE`].
    pub cam_text_style: Option<String>,
    /// Optional single line across the bottom of the composite movie.
    pub caption: Option<String>,
    /// The title of the saved video, set in the segment metadata.
    ///
    /// The default value of `None` means this value will not be set in the
    /// saved video.
    pub title: Option<String>,
    /// Save SVG and PNG intermediate images used to generate movies.
    #[serde(default)]
    pub save_debug_images: bool,
}

impl VideoOutputOptions {
    pub(crate) fn color(&self, id: u32) -> Option<&str> {
        let index = match &self.object_ids {
            Some(ids) => ids.iter().position(|&i| i == id)?,
            None => id as usize,
        };
        // An empty string preserves the configured SVG style.
        Some(if self.object_colors.is_empty() {
            ""
        } else {
            &self.object_colors[index % self.object_colors.len()]
        })
    }

    fn validate(self) -> Result<Valid<Self>> {
        if let Some(encoder) = &self.ffmpeg_codec {
            eyre::ensure!(
                self.codec == VideoCodecConfig::Ffmpeg,
                "ffmpeg_codec requires codec = \"ffmpeg\""
            );
            eyre::ensure!(
                !encoder.trim().is_empty(),
                "ffmpeg_codec must name an encoder"
            );
        }
        eyre::ensure!(self.columns != Some(0), "columns must be positive");
        eyre::ensure!(
            self.output_width
                .is_none_or(|w| w >= 2 && w.is_multiple_of(2)),
            "output_width must be positive and even"
        );
        for color in &self.object_colors {
            eyre::ensure!(
                color.len() == 7
                    && color.starts_with('#')
                    && color[1..].bytes().all(|b| b.is_ascii_hexdigit()),
                "Expected #RRGGBB object color, got {color}"
            );
        }
        if let Some(panel) = &self.arena {
            eyre::ensure!(
                panel.scale.is_none_or(|s| s.is_finite() && s > 0.)
                    && panel.offset.iter().all(|v| v.is_finite()),
                "invalid arena scale or offset"
            );
            eyre::ensure!(
                panel.view_azimuth_degrees.is_finite() && panel.view_elevation_degrees.is_finite(),
                "arena view angles must be finite"
            );
            eyre::ensure!(
                panel.scale_bar_length.is_finite() && panel.scale_bar_length > 0.,
                "arena scale_bar_length must be finite and positive"
            );
            eyre::ensure!(
                panel.camera_frustum_depth.is_finite() && panel.camera_frustum_depth > 0.,
                "arena camera_frustum_depth must be finite and positive"
            );
        }
        eyre::ensure!(
            self.time_dilation_factor
                .is_none_or(|v| v.is_finite() && v > 0.),
            "time_dilation_factor must be finite and positive"
        );
        let time_dilation_factor = if self.time_dilation_factor == Some(1.0) {
            None
        } else {
            self.time_dilation_factor
        };
        Ok(Valid(Self {
            time_dilation_factor,
            ..self
        }))
    }
}

/// The clock of the timestamps saved with the frames of the input videos,
/// which selects the BRAIDZ timestamps they are matched to.
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimestampClock {
    /// Use the clock named in the H.264 metadata of the video. For a video
    /// without it, require that the frame timestamps agree with exactly one
    /// of the clocks in the BRAIDZ archive.
    #[default]
    Automatic,
    /// `timestamp` in `data2d_distorted.csv.gz`.
    BraidTime,
    /// `cam_received_timestamp` in `data2d_distorted.csv.gz`.
    CameraHostReceiveTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BraidRetrackVideoConfig {
    /// The clock used to match video frames to the BRAIDZ archive. It is
    /// determined for each video and all videos must agree.
    #[serde(default, skip_serializing_if = "is_default")]
    pub timestamp_clock: TimestampClock,
    /// Specifies the maximum duration between frames to count as "synchronous",
    /// defaults to half of `frame_duration_microsecs`.
    pub sync_threshold_microseconds: Option<u64>,
    /// The interval between adjacent frames. Defaults to the value detected in
    /// the first frames of the given video inputs.
    pub frame_duration_microsecs: Option<u64>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub disable_local_time: bool,
    /// The first output frame to render, skipping prior frames
    pub skip_n_first_output_frames: Option<usize>,
    /// maximum number of frames to render
    pub max_num_frames: Option<usize>,
    /// Every `log_interval_frames` a status message will be displayed.
    pub log_interval_frames: Option<usize>,
    pub input_braidz: Option<String>,
    #[serde(default)]
    pub input_video: Vec<VideoSourceConfig>,
    pub output: Vec<OutputConfig>,
    #[serde(default)]
    pub processing_config: ProcessingConfig,
}

impl Default for BraidRetrackVideoConfig {
    fn default() -> Self {
        Self {
            timestamp_clock: TimestampClock::Automatic,
            sync_threshold_microseconds: None,
            frame_duration_microsecs: None,
            disable_local_time: false,
            skip_n_first_output_frames: None,
            max_num_frames: None,
            log_interval_frames: None,
            input_braidz: None,
            output: vec![OutputConfig::default()],
            input_video: vec![
                VideoSourceConfig::new("a.mkv"),
                VideoSourceConfig::new("b.mkv"),
                VideoSourceConfig::new("c.mkv"),
            ],
            processing_config: ProcessingConfig::default(),
        }
    }
}

impl Validate for BraidRetrackVideoConfig {
    /// Validate the configuration.
    ///
    /// If `basedir` is not `None`, it specifies the directory in which relative
    /// filenames are searched.
    fn validate<P: AsRef<Path>>(self, basedir: Option<P>) -> Result<Valid<Self>> {
        if self.input_video.is_empty() && self.input_braidz.is_none() {
            eyre::bail!("No input videos or braidz file. At least one source is required.")
        }

        // Validate `input_braidz`.
        let input_braidz = base_join(self.input_braidz, basedir.as_ref())?;

        // Validate `output`.
        let output = self
            .output
            .into_iter()
            .map(|output| output.validate(basedir.as_ref()))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .map(|o| o.0)
            .collect();

        // Validate `input_video`.
        let input_video = self
            .input_video
            .into_iter()
            .map(|source| source.validate(basedir.as_ref()))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .map(|iv| iv.0)
            .collect();

        Ok(Valid(Self {
            input_braidz,
            output,
            input_video,
            ..self
        }))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct VideoSourceConfig {
    pub filename: String,
    pub camera_name: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub timestamp_source: frame_source::TimestampSource,
    /// Show the images and their overlays turned by 180 degrees, for a camera
    /// which was mounted upside down. Affects only video outputs.
    #[serde(default, skip_serializing_if = "is_default")]
    pub rotate_180: bool,
}

/// returns `true` if the value is equal to
/// `Default::default()`.
fn is_default<T>(value: &T) -> bool
where
    T: PartialEq + Default,
{
    value == &T::default()
}

impl VideoSourceConfig {
    fn new(filename: &str) -> Self {
        Self {
            filename: filename.to_string(),
            ..Default::default()
        }
    }
}

impl Validate for VideoSourceConfig {
    /// Validate the configuration.
    ///
    /// If `basedir` is not `None`, it specifies the directory in which relative
    /// filenames are searched.
    fn validate<P: AsRef<Path>>(self, basedir: Option<P>) -> Result<Valid<Self>> {
        // Validate `filename`.
        let mut found = false;
        for extension in VALID_VIDEO_SOURCES.iter() {
            if self.filename.to_lowercase().ends_with(extension) {
                found = true;
                break;
            }
        }

        if !found {
            eyre::bail!(
                "Video source filename \"{}\" is not one of {:?}.",
                self.filename,
                VALID_VIDEO_SOURCES,
            )
        }
        let filename = base_join_inner(self.filename, basedir)?;

        Ok(Valid(Self { filename, ..self }))
    }
}

pub(crate) fn path_to_string<P: AsRef<Path>>(p: P) -> Result<String> {
    p.as_ref()
        .as_os_str()
        .to_os_string()
        .into_string()
        .map_err(|os_str| eyre::eyre!("path \"{}\" is not UTF8", os_str.to_string_lossy()))
}

/// If `filename` is relative, join it to `basedir` if possible.
fn base_join_inner<P: AsRef<Path>>(filename: String, basedir: Option<P>) -> Result<String> {
    fn maybe_join<P: AsRef<Path>>(filename: String, basedir: Option<P>) -> std::path::PathBuf {
        let p = std::path::PathBuf::from(filename);
        match (p.is_relative(), basedir) {
            (true, Some(dirpath)) => dirpath.as_ref().to_path_buf().join(p),
            _ => p,
        }
    }

    path_to_string(maybe_join(filename, basedir))
}

/// If `filename` is not None and is relative, join it to `basedir` if possible.
fn base_join<P: AsRef<Path>>(
    filename: Option<String>,
    basedir: Option<P>,
) -> Result<Option<String>> {
    let fname = filename.map(|s| base_join_inner(s, basedir)).transpose()?;
    Ok(fname)
}

#[test]
fn test_default_config_is_valid_and_serializable() -> Result<()> {
    let basedir: Option<String> = None;
    let cfg = BraidRetrackVideoConfig::default().validate(basedir)?;
    toml::to_string_pretty(&cfg.valid())?;
    Ok(())
}

#[test]
fn video_encoder_selection() -> Result<()> {
    for suffix in [
        "",
        "\n[video_options]",
        "\n[video_options]\ncodec = 'ffmpeg'",
    ] {
        let config: VideoOutputConfig = toml::from_str(&format!("filename = 'out.mp4'{suffix}"))?;
        assert_eq!(config.video_options.codec, VideoCodecConfig::Ffmpeg);
        assert!(config.video_options.ffmpeg_codec.is_none());
    }
    let opts: VideoOutputOptions = toml::from_str("ffmpeg_codec = 'h264_nvenc'")?;
    assert_eq!(
        opts.validate()?.valid().ffmpeg_codec.as_deref(),
        Some("h264_nvenc")
    );
    for codec in ["openh264", "lessavc"] {
        let mut opts: VideoOutputOptions = toml::from_str(&format!("codec = '{codec}'"))?;
        opts.clone().validate()?;
        opts.ffmpeg_codec = Some("libx264".into());
        assert!(opts.validate().is_err());
    }
    assert!(
        toml::from_str::<VideoOutputOptions>("ffmpeg_codec = ' '")?
            .validate()
            .is_err()
    );
    Ok(())
}
