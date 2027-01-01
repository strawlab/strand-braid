// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! type definitions for Braid configuration
use serde::{Deserialize, Serialize};

use braid_types::{BraidCameraConfig, FakeSyncConfig, TriggerType, TriggerboxConfig};

/// The Braid configuration error type.
#[derive(thiserror::Error, Debug)]
pub enum Error {
    #[error(
        "Braid does not support trigger_type = \"DeviceTimestamp\". Use PtpSync for compatible PTP cameras or TriggerboxV1 for hardware triggers."
    )]
    UnsupportedDeviceTimestamp,
    #[error(
        "PtpSync requires periodic_signal_period_usec in [trigger], for example 25000.0 for 40 fps"
    )]
    MissingPtpPeriod,
    #[error(
        "Invalid periodic_signal_period_usec = {0} in [trigger]. Use a finite value of at least 2 microseconds within the camera's supported range, for example 25000.0 for 40 fps."
    )]
    InvalidPtpPeriod(f64),
    #[error("lookup error on variable: {source}")]
    ShellExpandLookupVarError {
        #[from]
        source: shellexpand::LookupError<std::env::VarError>,
    },
    #[error("IO error: {source}")]
    IoError {
        #[from]
        source: std::io::Error,
    },
    #[error("TOML deserialization error: {source}")]
    TomlDeError {
        #[from]
        source: toml::de::Error,
    },
}

type Result<T> = std::result::Result<T, Error>;

/// The default value for [MainbrainConfig::http_api_server_addr].
pub const DEFAULT_HTTP_API_SERVER_ADDR: &str = "127.0.0.1:0";

fn default_http_api_server_addr() -> String {
    DEFAULT_HTTP_API_SERVER_ADDR.to_string()
}

/// The default value for [MainbrainConfig::output_base_dirname].
pub const DEFAULT_OUTPUT_BASE_DIRNAME: &str = "~/BRAID-DATA";

fn default_output_base_dirname() -> std::path::PathBuf {
    DEFAULT_OUTPUT_BASE_DIRNAME.into()
}

fn default_model_server_addr() -> std::net::SocketAddr {
    braid_types::DEFAULT_MODEL_SERVER_ADDR.parse().unwrap()
}

fn default_true() -> bool {
    true
}

/// Split `path` (which must be a file) into directory and filename component.
fn split_path<P: AsRef<std::path::Path>>(path: P) -> (std::path::PathBuf, std::path::PathBuf) {
    let path = path.as_ref();
    assert!(path.is_file());
    let mut components = path.components();
    let filename = components.next_back().unwrap().as_os_str().into();
    let dirname = components.as_path().into();
    (dirname, filename)
}

/// If `path` is relative, make it relative to `dirname`.
///
/// `path` must be utf-8 encoded and can start with a tilde, which is expanded
/// to the home directory.
fn fixup_relative_path(path: &mut std::path::PathBuf, dirname: &std::path::Path) -> Result<()> {
    let pathstr = path.as_os_str().to_str().unwrap();
    let expanded = shellexpand::full(&pathstr)?;
    *path = std::path::PathBuf::from(expanded.to_string());

    if path.is_relative() {
        *path = dirname.join(&path);
    }
    Ok(())
}

/// The sub-configuration of [BraidConfig] for `mainbrain` - the central
/// component of Braid that integrates information from multiple cameras and
/// performs tracking.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MainbrainConfig {
    /// Filename of the camera calibration, optional.
    ///
    /// Can contain shell variables such as `~`, `$A`, or `${B}`.
    ///
    /// If the filename ends with .pymvg or .json, it will be treated as a pymvg
    /// calibration file. Else it will be treated considered in the flydra XML
    /// calibration format.
    pub cal_fname: Option<std::path::PathBuf>,
    /// Directory where data should be saved. Can contain shell variables.
    /// Defaults to [DEFAULT_OUTPUT_BASE_DIRNAME].
    #[serde(default = "default_output_base_dirname")]
    pub output_base_dirname: std::path::PathBuf,
    /// Parameters for Kalman filter and data association
    #[serde(default = "braid_types::default_tracking_params_full_3d")]
    pub tracking_params: braid_types::TrackingParams,
    // Raising the mainbrain thread priority is currently disabled.
    // /// Parameters to potentially raise the mainbrain thread priority.
    // sched_policy_priority: Option<(i32, i32)>,
    /// Address of UDP port to send low-latency detection data
    pub lowlatency_camdata_udp_addr: Option<String>,
    #[serde(default)]
    pub lowlatency_camdata_udp_port: u16,
    /// Address of HTTP port for control API. This is specified in the format
    /// `IP:PORT` where:
    ///
    /// `IP` can be:
    ///  - a numerical IPv4 address:
    ///    - e.g. `1.1.1.1` uses the specific IP
    ///    - `127.0.0.1` for the loopback interface
    ///    - `0.0.0.0` to open the server on all available IPv4 interfaces
    ///  - a numerical IPv6 address:
    ///    - e.g. `[2001:db8:3333:4444:5555:6666:7777:8888]` uses the specific
    ///      IP
    ///    - `[::1]` for the loopback interface
    ///    - `[::]` to open the server on all available IPv6 interfaces
    ///  - a hostname which resolves to an IP address (depending on your DNS
    ///    configuration, resolves to either IPv4 or IPv6):
    ///    - `localhost` resolves to the IP address of the loopback interface
    ///    - e.g. `hostname` for a specific IP address
    ///
    /// `PORT` can be:
    ///  - `0` allows the operating system to choose an unassigned port
    ///    dynamically
    ///  - e.g. `1234` uses the specific port
    ///
    /// Set to `0.0.0.0:0` to be automatically assigned a public IP address with
    /// a dynamically assigned port.
    ///
    /// Both IPv4 and IPv6 addresses are accepted (see the format details
    /// above). Giving a non-localhost IP address makes Braid available remotely
    /// on the network. Remote clients must present an access token to connect.
    /// Using the unspecified IP address (`0.0.0.0` for IPv4 or `[::]` for IPv6)
    /// exposes the server on all network interfaces. Using port `0` lets the
    /// operating system pick a free port.
    ///
    /// The default value is set to [DEFAULT_HTTP_API_SERVER_ADDR].
    #[serde(default = "default_http_api_server_addr")]
    pub http_api_server_addr: String,
    /// Address of HTTP port for model server emitting realtime tracking results
    #[serde(default = "default_model_server_addr")]
    pub model_server_addr: std::net::SocketAddr,
    /// Save rows to data2d_distorted where nothing detected (saves timestamps)
    #[serde(default = "default_true")]
    pub save_empty_data2d: bool,
    /// Secret to use for signing HTTP cookies (base64 encoded)
    pub secret_base64: Option<String>,
    /// Client networks (CIDR notation, e.g. `100.64.0.0/10` for Tailscale or a
    /// WireGuard subnet) that are trusted to have already authenticated the
    /// peer. Requests from these networks are accepted without an access token,
    /// delegating authentication to the overlay network. Defaults to empty.
    ///
    /// Loopback (`127.0.0.0/8`, `::1`) is always trusted in addition to
    /// whatever is listed here and need not be given.
    #[serde(default)]
    pub trusted_networks: Vec<String>,
    /// Threshold duration before logging error (msec).
    ///
    /// If the image acquisition timestamp precedes the computed trigger
    /// timestamp, clearly an error has happened. This error must lie in the
    /// computation of the trigger timestamp. This specifies the threshold error
    /// at which an error is logged. (The underlying source of such errors
    /// remains unknown.)
    pub acquisition_duration_allowed_imprecision_msec: Option<f64>,
    /// The size of the buffer, in number of messages, used by the channel for
    /// sending data to disk.
    #[serde(default = "default_write_buffer_size_num_messages")]
    pub write_buffer_size_num_messages: usize,
}

impl std::default::Default for MainbrainConfig {
    fn default() -> Self {
        Self {
            cal_fname: None,
            output_base_dirname: default_output_base_dirname(),
            tracking_params: braid_types::default_tracking_params_full_3d(),
            // Raising the mainbrain thread priority is currently disabled.
            // sched_policy_priority: None,
            lowlatency_camdata_udp_addr: None,
            lowlatency_camdata_udp_port: Default::default(),
            http_api_server_addr: default_http_api_server_addr(),
            model_server_addr: default_model_server_addr(),
            save_empty_data2d: true,
            secret_base64: None,
            trusted_networks: Vec::new(),
            acquisition_duration_allowed_imprecision_msec:
                braid_types::DEFAULT_ACQUISITION_DURATION_ALLOWED_IMPRECISION_MSEC,
            write_buffer_size_num_messages: default_write_buffer_size_num_messages(),
        }
    }
}

pub const fn default_write_buffer_size_num_messages() -> usize {
    10000
}

/// The Braid configuration format used in [the Braid configuration `TOML`
/// file](https://strawlab.github.io/strand-braid/braid_configuration_and_launching.html).
///
/// This is the new configuration format. Backwards compatibility is maintained
/// by first attempting to deserialize with this definition.
///
/// See the types of each field for sub-configuration values.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BraidConfig {
    /// Mainbrain configuration
    #[serde(default = "MainbrainConfig::default")]
    pub mainbrain: MainbrainConfig,
    /// Triggerbox configuration.
    #[serde(default)]
    pub trigger: TriggerType,
    pub cameras: Vec<BraidCameraConfig>,
}

impl From<BraidConfig1> for BraidConfig {
    fn from(orig: BraidConfig1) -> BraidConfig {
        let trigger = match orig.trigger {
            None => TriggerType::FakeSync(FakeSyncConfig::default()),
            Some(x) => TriggerType::TriggerboxV1(x),
        };
        BraidConfig {
            mainbrain: orig.mainbrain,
            trigger,
            cameras: orig.cameras,
        }
    }
}

/// The old configuration format.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[doc(hidden)]
pub struct BraidConfig1 {
    pub mainbrain: MainbrainConfig,
    pub trigger: Option<TriggerboxConfig>,
    pub cameras: Vec<BraidCameraConfig>,
}

impl BraidConfig {
    /// For all paths which are relative, make them relative to the
    /// config file location.
    fn fixup_relative_paths(&mut self, orig_path: &std::path::Path) -> Result<()> {
        let (dirname, _orig_path) = split_path(orig_path);

        // fixup self.mainbrain.cal_fname
        if let Some(cal_fname) = self.mainbrain.cal_fname.as_mut() {
            fixup_relative_path(cal_fname, &dirname)?;
        }

        // fixup self.mainbrain.output_base_dirname
        fixup_relative_path(&mut self.mainbrain.output_base_dirname, &dirname)?;

        // fixup self.cameras.camera_settings_filename
        for camera_config in self.cameras.iter_mut() {
            if let Some(ref mut camera_settings_filename) =
                camera_config.camera_settings_filename.as_mut()
            {
                fixup_relative_path(camera_settings_filename, &dirname)?;
            }
            if let Some(sim_scenario_filename) = camera_config.sim_scenario_filename.as_mut() {
                fixup_relative_path(sim_scenario_filename, &dirname)?;
            }
        }

        Ok(())
    }
}

impl std::default::Default for BraidConfig {
    fn default() -> Self {
        Self {
            mainbrain: MainbrainConfig::default(),
            // This `trigger` field has a different default than
            // TriggerType::default() in order to show the user (who will query
            // this with the `braid default-config` command) how to configure
            // the trigger box.
            trigger: TriggerType::TriggerboxV1(TriggerboxConfig::default()),
            cameras: vec![
                BraidCameraConfig::default_absdiff_config("fake-camera-1".to_string()),
                BraidCameraConfig::default_absdiff_config("fake-camera-2".to_string()),
                BraidCameraConfig::default_absdiff_config("fake-camera-3".to_string()),
            ],
        }
    }
}

/// Parse a `.toml` file and return a [BraidConfig] structure.
pub fn parse_config_file<P: AsRef<std::path::Path>>(fname: P) -> Result<BraidConfig> {
    use std::io::Read;

    let mut file = std::fs::File::open(fname.as_ref())?;
    let mut contents = String::new();
    file.read_to_string(&mut contents)?;
    let mut cfg = parse_config(&contents)?;
    cfg.fixup_relative_paths(fname.as_ref())?;
    Ok(cfg)
}

fn parse_config(contents: &str) -> Result<BraidConfig> {
    let cfg: BraidConfig = match toml::from_str(contents) {
        Ok(cfg) => cfg,
        Err(err_cfg2) => {
            let cfg1: BraidConfig1 = match toml::from_str(contents) {
                Ok(cfg1) => cfg1,
                Err(err_cfg1) => {
                    tracing::error!(
                        "parsing config file first as BraidConfig failed \
                    and then again as BraidConfig1 failed. The parse error for \
                    BraidConfig1 is: {}\n The original error when parsing \
                    BraidConfig will now be raised.",
                        err_cfg1
                    );
                    return Err(err_cfg2.into());
                }
            };
            BraidConfig::from(cfg1)
        }
    };
    // Check live Braid support here so archived configurations still deserialize.
    match &cfg.trigger {
        TriggerType::DeviceTimestamp => return Err(Error::UnsupportedDeviceTimestamp),
        TriggerType::PtpSync(ptp) => {
            let period = ptp
                .periodic_signal_period_usec
                .ok_or(Error::MissingPtpPeriod)?;
            // Strand Camera compares against half the period in whole microseconds.
            // Braid converts the period to u64 nanoseconds for frame numbering.
            if !(period >= 2.0 && period * 1000.0 < u64::MAX as f64) {
                return Err(Error::InvalidPtpPeriod(period));
            }
        }
        TriggerType::TriggerboxV1(_) | TriggerType::FakeSync(_) => {}
    }
    Ok(cfg)
}

#[cfg(test)]
mod trigger_tests {
    use super::*;

    #[test]
    fn live_ptp_requires_a_usable_period() {
        let config = r#"
            cameras = []
            [trigger]
            trigger_type = "PtpSync"
        "#;
        assert!(matches!(parse_config(config), Err(Error::MissingPtpPeriod)));
        let parse = |value| parse_config(&format!("{config}periodic_signal_period_usec = {value}"));
        for value in [
            "-1.0", "0.0", "0.0001", "1.999", "nan", "inf", "-inf", "1e30",
        ] {
            assert!(
                matches!(parse(value), Err(Error::InvalidPtpPeriod(_))),
                "{value}"
            );
        }
        for value in ["2.0", "25000.0", "16666.667"] {
            parse(value).unwrap();
        }
    }

    #[test]
    fn device_timestamp_is_readable_but_unsupported_for_live_braid() {
        let config = r#"
            cameras = []
            [trigger]
            trigger_type = "DeviceTimestamp"
        "#;
        assert!(toml::from_str::<BraidConfig>(config).is_ok());
        assert!(matches!(
            parse_config(config),
            Err(Error::UnsupportedDeviceTimestamp)
        ));
    }
}

#[cfg(test)]
mod valid_region_tests {
    use super::*;
    use braid_types::BraidCameraConfig;
    use flydra_feature_detector_types::ImPtDetectCfg;
    use strand_http_video_streaming_types::{PolygonParams, Shape};

    /// Build a camera config whose `valid_region` is a polygon.
    fn polygon_camera_config() -> BraidCameraConfig {
        let mut cam = BraidCameraConfig::default_absdiff_config("Basler-40116750".to_string());
        cam.point_detection_config.valid_region = Shape::Polygon(PolygonParams {
            points: vec![
                (100.0, 50.0),
                (600.0, 50.0),
                (600.0, 400.0),
                (350.0, 480.0),
                (100.0, 400.0),
            ],
        });
        cam
    }

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn show_polygon_valid_region_toml() -> TestResult {
        let cfg = BraidConfig {
            cameras: vec![polygon_camera_config()],
            ..Default::default()
        };
        let buf = toml::to_string_pretty(&cfg)?;
        println!("--- full braid config .toml ---\n{buf}");

        let cfg2: BraidConfig = toml::from_str(&buf)?;
        assert_eq!(cfg.cameras, cfg2.cameras);
        Ok(())
    }

    #[test]
    fn parse_polygon_valid_region_toml() -> TestResult {
        // The minimal form: `ImPtDetectCfg` defaults every field, so a user
        // restricting the tracking region writes only the region.
        let buf = r#"
[mainbrain]
output_base_dirname = "DATA"

[[cameras]]
name = "Basler-40116750"

[cameras.point_detection_config.valid_region.Polygon]
points = [
    [100.0, 50.0],
    [600.0, 50.0],
    [600.0, 400.0],
    [350.0, 480.0],
    [100.0, 400.0],
]
"#;
        let cfg: BraidConfig = toml::from_str(buf)?;
        let expected_region = Shape::Polygon(PolygonParams {
            points: vec![
                (100.0, 50.0),
                (600.0, 50.0),
                (600.0, 400.0),
                (350.0, 480.0),
                (100.0, 400.0),
            ],
        });
        assert_eq!(
            cfg.cameras[0].point_detection_config,
            ImPtDetectCfg {
                valid_region: expected_region,
                ..Default::default()
            },
            "only valid_region should differ from the defaults"
        );
        Ok(())
    }

    /// The forms documented in the user's guide must parse. These are copied
    /// from `docs/user-docs/users-guide/src/parameters_for_object_detection_and_tracking.md`.
    #[test]
    fn documented_valid_region_forms_parse() -> TestResult {
        use strand_http_video_streaming_types::CircleParams;

        let one_circle = r#"
[[cameras]]
name = "Basler-40116750"

[cameras.point_detection_config.valid_region.Circle]
center_x = 320
center_y = 256
radius = 200
"#;
        let cfg: BraidConfig = toml::from_str(one_circle)?;
        assert_eq!(
            cfg.cameras[0].point_detection_config.valid_region,
            Shape::Circle(CircleParams {
                center_x: 320,
                center_y: 256,
                radius: 200,
            })
        );

        let two_circles = r#"
[[cameras]]
name = "Basler-40116750"

[[cameras.point_detection_config.valid_region.MultipleCircles]]
center_x = 160
center_y = 256
radius = 120

[[cameras.point_detection_config.valid_region.MultipleCircles]]
center_x = 480
center_y = 256
radius = 120
"#;
        let cfg: BraidConfig = toml::from_str(two_circles)?;
        assert_eq!(
            cfg.cameras[0].point_detection_config.valid_region,
            Shape::MultipleCircles(vec![
                CircleParams {
                    center_x: 160,
                    center_y: 256,
                    radius: 120,
                },
                CircleParams {
                    center_x: 480,
                    center_y: 256,
                    radius: 120,
                },
            ])
        );

        let everything = r#"
[[cameras]]
name = "Basler-40116750"

[cameras.point_detection_config]
valid_region = "Everything"
"#;
        let cfg: BraidConfig = toml::from_str(everything)?;
        assert_eq!(
            cfg.cameras[0].point_detection_config.valid_region,
            Shape::Everything
        );

        // The concave example from the guide.
        let u_shape = r#"
[[cameras]]
name = "Basler-40116750"

[cameras.point_detection_config.valid_region.Polygon]
points = [
    [0.0, 0.0],
    [640.0, 0.0],
    [640.0, 512.0],
    [400.0, 512.0],
    [400.0, 150.0],
    [240.0, 150.0],
    [240.0, 512.0],
    [0.0, 512.0],
]
"#;
        let cfg: BraidConfig = toml::from_str(u_shape)?;
        match &cfg.cameras[0].point_detection_config.valid_region {
            Shape::Polygon(p) => assert_eq!(p.points.len(), 8),
            other => panic!("expected a polygon, got {other:?}"),
        }

        Ok(())
    }

    #[test]
    fn show_polygon_valid_region_yaml() -> TestResult {
        // Strand Camera's browser UI and its saved-to-disk object detection
        // config use YAML rather than TOML.
        let cfg: ImPtDetectCfg = polygon_camera_config().point_detection_config;
        let buf = strand_yaml::to_string(&cfg)?;
        println!("--- ImPtDetectCfg .yaml ---\n{buf}");
        let cfg2: ImPtDetectCfg = strand_yaml::from_str(&buf)?;
        assert_eq!(cfg, cfg2);
        Ok(())
    }
}
