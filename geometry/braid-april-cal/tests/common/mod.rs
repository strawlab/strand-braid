// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use ads_webasm::components::{CsvData, MaybeCsvData, parse_csv};
use apriltag_detection_writer::AprilConfig;
use braid_april_cal::{CalibrationResult, get_apriltag_cfg};
use braid_apriltag_types::AprilTagCoords2D;

pub fn csv<T: serde::de::DeserializeOwned>(name: &str, buf: &[u8]) -> anyhow::Result<CsvData<T>> {
    match parse_csv(name.into(), buf) {
        MaybeCsvData::Valid(data) => Ok(data),
        MaybeCsvData::Empty => anyhow::bail!("empty fixture {name}"),
        MaybeCsvData::ParseFail(err) => anyhow::bail!("parsing {name}: {err}"),
    }
}

pub fn detections(name: &str, buf: &[u8]) -> anyhow::Result<(AprilConfig, Vec<AprilTagCoords2D>)> {
    let data = csv::<AprilTagCoords2D>(name, buf)?;
    Ok((get_apriltag_cfg(data.raw_buf())?, data.rows().to_vec()))
}

/// Triangulate each AprilTag seen by at least two cameras and return the
/// distance of each triangulated point from its known 3D coordinates.
pub fn reconstruction_errors(cal_result: &CalibrationResult) -> anyhow::Result<Vec<f64>> {
    let mut by_id: std::collections::BTreeMap<i32, Vec<_>> = Default::default();
    for (cam_name, points) in cal_result.points.iter() {
        for pt in points {
            by_id.entry(pt.id).or_default().push((cam_name, pt));
        }
    }

    let mut dists = Vec::new();
    for obs in by_id.values().filter(|obs| obs.len() >= 2) {
        let undistorted: Vec<_> = obs
            .iter()
            .map(|(cam_name, pt)| {
                let cam = cal_result.cam_system.cam_by_name(cam_name).unwrap();
                let distorted = cam_geom::Pixels::new(
                    nalgebra::Vector2::new(pt.image_point[0], pt.image_point[1]).transpose(),
                );
                let undistorted: braid_mvg::UndistortedPixel<f64> =
                    cam.intrinsics().undistort(&distorted).into();
                (cam_name.to_string(), undistorted)
            })
            .collect();
        let found = cal_result.cam_system.find3d(&undistorted)?;
        let expected = nalgebra::Point3::from_slice(&obs[0].1.object_point);
        dists.push(nalgebra::distance(&found.coords, &expected));
    }
    Ok(dists)
}
