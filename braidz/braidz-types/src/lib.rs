// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! core type definitions for braidz files
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use braid_types::{CamNum, TrackingParams};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BraidMetadata {
    // backward-incompatible changes here require a BRAID_SCHEMA bump (see its definition)
    pub schema: u16, // BraidMetadataSchemaTag
    pub git_revision: String,
    /// When the recording started, with the UTC offset of the recording
    /// computer at that time.
    ///
    /// The time zone of this value is a fixed UTC offset. It is stored as an
    /// RFC 3339 string, e.g. `2020-11-04T17:41:58.039288607+01:00`.
    #[serde(default, with = "strand_datetime_conversion::rfc3339::option")]
    pub original_recording_time: Option<jiff::ZonedDateTime>,
    /// The IANA name of the time zone of the recording computer when the
    /// recording started, e.g. `Europe/Berlin`.
    ///
    /// [Self::original_recording_time] has the UTC offset then in effect.
    /// This says which time zone that offset belongs to, and so also what the
    /// offset is at other times in the recording, e.g. after a change to or
    /// from daylight saving time.
    ///
    /// `None` if the recording computer could not name its time zone. Files
    /// saved before this field existed do not store it. For those,
    /// `braidz-parser` fills it in with the name it finds in `textlog.csv`,
    /// provided the textlog was written at the recording time and that time
    /// zone has the UTC offset of [Self::original_recording_time] then.
    ///
    /// The name is as the recording computer gave it. It may be missing from
    /// the time zone database of the computer reading the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_recording_time_zone: Option<String>,
    pub save_empty_data2d: bool,
    /// The name of the saving program.
    ///
    /// This is new in schema 3 and the default value
    /// when loading old files is "".
    #[serde(default = "default_saving_program_name")]
    pub saving_program_name: String,
    /// When the saving program wrote this file, in UTC.
    ///
    /// Like [Self::saving_program_name] and [Self::git_revision], this is
    /// about the writing of this file and not about the recording. In a
    /// recording it is within moments of [Self::original_recording_time]. In
    /// a file made later from a recording (e.g. by retracking) it is when
    /// that was done, while [Self::original_recording_time] is still that of
    /// the recording.
    ///
    /// `None` in files saved before this field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saving_time: Option<jiff::Timestamp>,
    /// With `PtpSync` triggering, how many seconds PTP time was taken to be
    /// ahead of UTC when the `timestamp` columns were computed from the
    /// cameras' `device_timestamp` values: the
    /// [utc_offset_secs](braid_types::PtpSyncConfig::utc_offset_secs) of the
    /// run. See
    /// [PTP time, UTC and TAI](braid_types::PtpSyncConfig#ptp-time-utc-and-tai).
    ///
    /// `None` without `PtpSync` triggering, and in files saved before this
    /// field existed; `PtpSync` recordings among those took the offset as 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ptp_utc_offset_secs: Option<i32>,
}

fn default_saving_program_name() -> String {
    "".to_string()
}

/// A summary of a braidz file (or braid directory).
///
/// Even for a many-gigabyte braidz file, this is expected to allocate
/// megabytes, but not gigabytes, of memory and will contain a summary of the
/// data such as filename, calibration, images, reconstruction quality metrics,
/// and so on. It will not load the entire braidz file to memory.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BraidzSummary {
    /// The filename of the braidz file or braid directory.
    pub filename: String,
    /// Number of bytes in a braidz file. (This is meaningless for braid directories.)
    pub filesize: u64,
    pub metadata: BraidMetadata,
    pub cam_info: CamInfo,
    pub expected_fps: f64,
    pub calibration_info: Option<CalibrationSummary>,
    pub data2d_summary: Option<Data2dSummary>,
    pub kalman_estimates_summary: Option<KalmanEstimatesSummary>,
    pub reconstruct_latency_usec_summary: Option<HistogramSummary>,
    pub reprojection_distance_100x_pixels_summary: Option<HistogramSummary>,
}

/// A summary of a multi-camera calibration
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CalibrationSummary {
    /// If `Some(n)`, material with refractive index `n` at z<0.
    pub water: Option<f64>,
    /// All the cameras in this system.
    pub cameras: Vec<CameraSummary>,
}

impl From<CalibrationInfo> for CalibrationSummary {
    fn from(orig: CalibrationInfo) -> Self {
        Self {
            water: orig.water,
            cameras: orig
                .cameras
                .cams_by_name()
                .iter()
                .map(|(name, cam)| CameraSummary::new(name, cam))
                .collect(),
        }
    }
}

/// A summary of a camera calibration
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CameraSummary {
    pub name: String,
    pub camera_center: (f64, f64, f64),
    pub fx: f64,
    pub fy: f64,
    pub distortion: Option<Vec<f64>>,
}

impl CameraSummary {
    pub fn new(name: &str, cam: &braid_mvg::Camera<f64>) -> Self {
        let cc = cam.extrinsics().camcenter();
        let fx = cam.intrinsics().fx();
        let fy = cam.intrinsics().fy();
        let d = cam.intrinsics().distortion();
        let distortion = if d.is_linear() {
            None
        } else {
            Some(d.coefficients().to_vec())
        };
        Self {
            name: name.into(),
            camera_center: (cc[0], cc[1], cc[2]),
            distortion,
            fx,
            fy,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct CamInfo {
    pub camn2camid: BTreeMap<CamNum, String>,
    pub camid2camn: BTreeMap<String, CamNum>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HistogramSummary {
    /// the number of points in the histogram
    pub len: u64,
    pub mean: f64,
    pub min: u64,
    pub max: u64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CalibrationInfo {
    /// If `Some(n)`, material with refractive index `n` at z<0.
    pub water: Option<f64>,
    /// All the cameras in this system.
    pub cameras: braid_mvg::MultiCameraSystem<f64>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Data2dSummary {
    pub num_cameras_with_data: u16,
    pub num_rows: u64,
    pub frame_limits: [u64; 2],
    pub time_limits: [jiff::Timestamp; 2],
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct KalmanEstimatesSummary {
    pub num_trajectories: u32,
    pub x_limits: [f64; 2],
    pub y_limits: [f64; 2],
    pub z_limits: [f64; 2],
    pub num_rows: u64,
    pub tracking_parameters: TrackingParams,
    /// The sum of total distance in all trajectories.
    pub total_distance: f64,
}

pub fn camera_name_from_filename<P: AsRef<std::path::Path>>(
    full_path: P,
) -> (String, Option<String>) {
    let filename = full_path
        .as_ref()
        .file_name()
        .unwrap()
        .to_os_string()
        .to_str()
        .unwrap()
        .to_string();

    const MOVIE_REGEXP: &str = r"^movie\d{8}_\d{6}(?:.?\d*)_(.*).(?:mp4|mkv|fmf|h264|fmf\.gz)$";
    let movie_re = regex::Regex::new(MOVIE_REGEXP).unwrap();
    let cam_from_filename = movie_re.captures(&filename).map(|caps| {
        // get the raw camera name
        caps.get(1).unwrap().as_str().to_string()
    });
    (filename, cam_from_filename)
}

#[test]
fn test_cam_from_filename() {
    // prior to adding subseconds
    let fname1 = "dir1/movie20211108_084523_Basler-22445994.mp4";
    let (_, cam) = camera_name_from_filename(fname1);
    assert_eq!(cam, Some("Basler-22445994".to_string()));

    // with subseconds
    let fname2 = "movie20240302_144852.000002145_Basler-40454395.mp4";
    let (_, cam) = camera_name_from_filename(fname2);
    assert_eq!(cam, Some("Basler-40454395".to_string()));
}

#[cfg(test)]
mod tests {
    use super::BraidMetadata;

    #[test]
    fn recording_time_keeps_utc_offset() -> Result<(), Box<dyn std::error::Error>> {
        // From a real file recorded at UTC+01:00. The offset must survive a
        // round trip regardless of the timezone of the computer reading it.
        let yaml = "schema: 1
git_revision: f801a2d7ae24e7138a463ea8be9dd6c5d5919254
original_recording_time: \"2020-11-04T17:41:58.039288607+01:00\"
save_empty_data2d: true
";
        let md: BraidMetadata = strand_yaml::from_str(yaml)?;
        let t = md.original_recording_time.clone().unwrap();
        assert_eq!(t.offset().seconds(), 3600);
        assert_eq!(
            strand_datetime_conversion::to_rfc3339(&t),
            "2020-11-04T17:41:58.039288607+01:00"
        );

        let written = strand_yaml::to_string(&md)?;
        assert!(
            written.contains("original_recording_time: 2020-11-04T17:41:58.039288607+01:00"),
            "{written}"
        );

        // This file predates the time zone name, and none is written for it.
        assert_eq!(md.original_recording_time_zone, None);
        assert!(
            !written.contains("original_recording_time_zone"),
            "{written}"
        );
        Ok(())
    }

    #[test]
    fn recording_time_zone_is_stored_next_to_recording_time()
    -> Result<(), Box<dyn std::error::Error>> {
        let yaml = "schema: 3
git_revision: 5e9d3b9ac39cecc5328ffd71890f321c9c1addce
original_recording_time: 2026-06-25T17:16:03.339709124+02:00
original_recording_time_zone: Europe/Berlin
save_empty_data2d: true
saving_program_name: braid
";
        let md: BraidMetadata = strand_yaml::from_str(yaml)?;
        assert_eq!(
            md.original_recording_time_zone.as_deref(),
            Some("Europe/Berlin")
        );
        assert_eq!(md.saving_time, None);
        // The datetime itself stays plain RFC 3339, which is what readers
        // from before this field existed (and other software) can parse.
        assert_eq!(strand_yaml::to_string(&md)?, yaml);
        Ok(())
    }

    #[test]
    fn saving_time_is_a_utc_instant() -> Result<(), Box<dyn std::error::Error>> {
        // A retracked file: saved months after the recording it is made from.
        let yaml = "schema: 3
git_revision: 5e9d3b9ac39cecc5328ffd71890f321c9c1addce
original_recording_time: 2026-06-25T17:16:03.339709124+02:00
original_recording_time_zone: Europe/Berlin
save_empty_data2d: true
saving_program_name: braid-offline-retrack
saving_time: 2026-11-21T06:58:52.59611865Z
";
        let md: BraidMetadata = strand_yaml::from_str(yaml)?;
        let saving_time = md.saving_time.unwrap();
        assert_eq!(saving_time.to_string(), "2026-11-21T06:58:52.59611865Z");
        let recording_time = md.original_recording_time.as_ref().unwrap().timestamp();
        assert!(saving_time > recording_time);
        assert_eq!(strand_yaml::to_string(&md)?, yaml);
        Ok(())
    }
}
