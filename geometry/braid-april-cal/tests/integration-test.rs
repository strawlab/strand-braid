// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use braid_april_cal::*;

use opencv_ros_camera::NamedIntrinsicParameters;

mod common;

fn gen_cal() -> anyhow::Result<CalibrationResult> {
    let fiducial_3d_coords = common::csv::<Fiducial3DCoords>(
        "apriltags_coordinates.csv",
        include_bytes!("apriltags_coordinates.csv"),
    )?
    .rows()
    .to_vec();
    let mut per_camera_2d = std::collections::BTreeMap::new();
    for (name, buf) in [
        (
            "22055_apriltags20210824_164901.csv",
            include_bytes!("22055_apriltags20210824_164901.csv").as_slice(),
        ),
        (
            "25042_apriltags20210824_164949.csv",
            include_bytes!("25042_apriltags20210824_164949.csv").as_slice(),
        ),
        (
            "25383_apriltags20210824_165042.csv",
            include_bytes!("25383_apriltags20210824_165042.csv").as_slice(),
        ),
    ] {
        let (cfg, rows) = common::detections(name, buf)?;
        per_camera_2d.insert(cfg.camera_name.clone(), (cfg, rows));
    }

    let src_data = CalData {
        fiducial_3d_coords,
        per_camera_2d,
        known_good_intrinsics: None,
    };

    let cal_result = run_sqpnp_or_dlt(&src_data)?;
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
    Ok(cal_result)
}

/// Triangulate each AprilTag seen by at least two cameras and compare with its
/// known 3D coordinates.
#[test]
fn test_reconstruction() -> anyhow::Result<()> {
    let cal_result = gen_cal()?;
    let dists = common::reconstruction_errors(&cal_result)?;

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
    Ok(())
}

#[test]
fn test_calibration_xml() -> anyhow::Result<()> {
    let cal_result = gen_cal()?;

    let xml_str = cal_result.to_flydra_xml()?;

    use flydra_mvg::FlydraMultiCameraSystem;
    let loaded: FlydraMultiCameraSystem<f64> =
        FlydraMultiCameraSystem::from_flydra_xml(xml_str.as_bytes())?;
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
    Ok(())
}

#[test]
fn test_calibration_pymvg() -> anyhow::Result<()> {
    let cal_result = gen_cal()?;

    let mut pymvg_json_buf = Vec::new();
    cal_result.cam_system.to_pymvg_writer(&mut pymvg_json_buf)?;

    use braid_mvg::MultiCameraSystem;
    let loaded: MultiCameraSystem<f64> =
        MultiCameraSystem::from_pymvg_json(pymvg_json_buf.as_slice())?;

    for (cam_name, points) in cal_result.points.iter() {
        let cam = loaded.cam_by_name(cam_name).unwrap();
        let actual = compute_mean_reproj_dist(cam, points);
        let expected = cal_result.mean_reproj_dist.get(cam_name).unwrap();
        assert!(
            (actual - expected).abs() < 1e-10,
            "Reprojection error different after saving and loading calibration."
        );
    }
    Ok(())
}

#[test]
fn solve_pnp_with_prior_intrinsics() -> anyhow::Result<()> {
    let fiducial_3d_coords = common::csv::<Fiducial3DCoords>(
        "data-single-cam/apriltags_coordinates.csv",
        include_bytes!("data-single-cam/apriltags_coordinates.csv"),
    )?
    .rows()
    .to_vec();
    let (cfg, rows) = common::detections(
        "data-single-cam/all.csv",
        include_bytes!("data-single-cam/all.csv"),
    )?;
    let cam_name = cfg.camera_name.clone();
    let per_camera_2d = std::collections::BTreeMap::from([(cam_name.clone(), (cfg, rows))]);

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
