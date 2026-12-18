// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use ads_webasm::components::{MaybeCsvData, parse_csv};
use braid_april_cal::*;
use braid_apriltag_types::AprilTagCoords2D;

use opencv_ros_camera::NamedIntrinsicParameters;

fn gen_cal() -> CalibrationResult {
    let fiducial_3d_coords_buf = include_bytes!("apriltags_coordinates.csv");
    let fiducial_3d_coords =
        parse_csv::<Fiducial3DCoords>("apriltags_coordinates.csv".into(), fiducial_3d_coords_buf);
    let fiducial_3d_coords = match fiducial_3d_coords {
        MaybeCsvData::Valid(data) => data.rows().to_vec(),
        _ => panic!("failed parsing"),
    };

    let cams_bufs = vec![
        include_bytes!("22055_apriltags20210824_164901.csv").to_vec(),
        include_bytes!("25042_apriltags20210824_164949.csv").to_vec(),
        include_bytes!("25383_apriltags20210824_165042.csv").to_vec(),
    ];

    let per_camera_2d = cams_bufs
        .into_iter()
        .map(|buf| {
            let detections = parse_csv::<AprilTagCoords2D>("camera-detections.csv".into(), &buf);
            match detections {
                MaybeCsvData::Valid(csv_data) => {
                    let datavec = csv_data.rows().to_vec();
                    let raw_buf: &[u8] = csv_data.raw_buf();
                    let cfg = get_apriltag_cfg(raw_buf).unwrap();
                    (cfg.camera_name.clone(), (cfg, datavec))
                }
                _ => panic!("failed parsing"),
            }
        })
        .collect();

    let src_data = CalData {
        fiducial_3d_coords,
        per_camera_2d,
        known_good_intrinsics: None,
    };

    let cal_result = run_sqpnp_or_dlt(&src_data).unwrap();
    assert_eq!(
        cal_result.cam_system.cams_by_name().len(),
        src_data.per_camera_2d.len()
    );

    assert_eq!(
        cal_result.cam_system.cams_by_name().len(),
        cal_result.mean_reproj_dist.len(),
    );

    for (cam_name, reproj_dist) in cal_result.mean_reproj_dist.iter() {
        println!("Camera {}: mean reproj dist: {}", cam_name, reproj_dist);
        assert!(*reproj_dist < 2.5);
    }
    cal_result
}

/// Triangulate each AprilTag seen by at least two cameras and compare with its
/// known 3D coordinates.
#[test]
fn test_reconstruction() {
    let cal_result = gen_cal();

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

    assert!(dists.len() > 10);
    let mean = dists.iter().sum::<f64>() / dists.len() as f64;
    println!(
        "mean 3D reconstruction error of {} points: {mean}",
        dists.len()
    );
    // DLT followed by a distortion-only fit gave 0.20 here, the restricted fit
    // with square pixels gives 0.15 (and 0.09 with separate fx and fy, which
    // absorb an apparent error in the tags' z coordinates).
    assert!(mean < 0.17);
}

#[test]
fn test_calibration_xml() {
    let cal_result = gen_cal();

    let xml_str = cal_result.to_flydra_xml().unwrap();

    use flydra_mvg::FlydraMultiCameraSystem;
    let loaded: FlydraMultiCameraSystem<f64> =
        FlydraMultiCameraSystem::from_flydra_xml(xml_str.as_bytes()).unwrap();
    if loaded.has_refractive_boundary() {
        todo!("test XML calibration with water.");
    }

    for (cam_name, points) in cal_result.points.iter() {
        let cam = loaded.system().cam_by_name(cam_name).unwrap();
        let actual = compute_mean_reproj_dist(cam, points);
        let expected = cal_result.mean_reproj_dist.get(cam_name).unwrap();
        assert!(
            (actual - expected).abs() < 1e-10,
            "Reprojection error different after saving and loading calibration."
        );
    }
}

#[test]
fn test_calibration_pymvg() {
    let cal_result = gen_cal();

    let mut pymvg_json_buf = Vec::new();
    cal_result
        .cam_system
        .to_pymvg_writer(&mut pymvg_json_buf)
        .unwrap();

    use braid_mvg::MultiCameraSystem;
    let loaded: MultiCameraSystem<f64> =
        MultiCameraSystem::from_pymvg_json(pymvg_json_buf.as_slice()).unwrap();

    for (cam_name, points) in cal_result.points.iter() {
        let cam = loaded.cam_by_name(cam_name).unwrap();
        let actual = compute_mean_reproj_dist(cam, points);
        let expected = cal_result.mean_reproj_dist.get(cam_name).unwrap();
        assert!(
            (actual - expected).abs() < 1e-10,
            "Reprojection error different after saving and loading calibration."
        );
    }
}

#[test]
fn solve_pnp_with_prior_intrinsics() -> anyhow::Result<()> {
    let fiducial_3d_coords_buf = include_bytes!("data-single-cam/apriltags_coordinates.csv");
    let fiducial_3d_coords = parse_csv::<Fiducial3DCoords>(
        "data-single-cam/apriltags_coordinates.csv".into(),
        fiducial_3d_coords_buf,
    );
    let fiducial_3d_coords = match fiducial_3d_coords {
        MaybeCsvData::Valid(data) => data.rows().to_vec(),
        _ => panic!("failed parsing"),
    };

    let cams_bufs = vec![include_bytes!("data-single-cam/all.csv").to_vec()];

    let mut cam_name = None;
    let per_camera_2d: std::collections::BTreeMap<_, _> = cams_bufs
        .into_iter()
        .map(|buf| {
            let detections = parse_csv::<AprilTagCoords2D>("camera-detections.csv".into(), &buf);
            match detections {
                MaybeCsvData::Valid(csv_data) => {
                    let datavec = csv_data.rows().to_vec();
                    let raw_buf: &[u8] = csv_data.raw_buf();
                    let cfg = get_apriltag_cfg(raw_buf).unwrap();
                    assert!(cam_name.is_none()); // this is a single camera test
                    cam_name = Some(cfg.camera_name.clone());
                    (cfg.camera_name.clone(), (cfg, datavec))
                }
                _ => panic!("failed parsing"),
            }
        })
        .collect();

    let cam_name = cam_name.unwrap();

    let mut all_intrinsics = std::collections::BTreeMap::new();
    let intrinsics_yaml =
        include_str!("data-single-cam/Basler_22149788.20230613_155639.yaml").as_bytes();
    let mut named_intrinsics: NamedIntrinsicParameters<f64> =
        opencv_ros_camera::from_ros_yaml(intrinsics_yaml)?;
    // Would like to use name in .yaml file, but this has been converted to "ROS form".
    named_intrinsics.name = cam_name.clone();

    all_intrinsics.insert(cam_name.clone(), named_intrinsics);

    // These tags are all at z = 0. Without intrinsics, that is refused.
    let without_intrinsics = CalData {
        fiducial_3d_coords: fiducial_3d_coords.clone(),
        per_camera_2d: per_camera_2d.clone(),
        known_good_intrinsics: None,
    };
    let err = run_sqpnp_or_dlt(&without_intrinsics).err().unwrap();
    assert!(err.msg.contains("one plane"), "{err}");

    let src_data = CalData {
        fiducial_3d_coords,
        per_camera_2d,
        known_good_intrinsics: Some(all_intrinsics),
    };

    let cal_result = run_sqpnp_or_dlt(&src_data)?;

    dbg!(&cal_result.mean_reproj_dist);
    assert_eq!(cal_result.mean_reproj_dist.keys().len(), 1);

    let mean_reproj_dist = cal_result.mean_reproj_dist[&cam_name];
    assert!(mean_reproj_dist < 10.0);

    Ok(())
}
