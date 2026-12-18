// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use braid_april_cal::CalibrationResult;

/// Triangulate each AprilTag seen by at least two cameras and return the
/// distance of each triangulated point from its known 3D coordinates.
pub fn reconstruction_errors(cal_result: &CalibrationResult) -> Vec<f64> {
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
        let found = cal_result.cam_system.find3d(&undistorted).unwrap();
        let expected = nalgebra::Point3::from_slice(&obs[0].1.object_point);
        dists.push(nalgebra::distance(&found.coords, &expected));
    }
    dists
}
