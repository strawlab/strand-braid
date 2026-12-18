// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Tests with AprilTag data from 2025-02-19: five cameras, 11 tags with
//! surveyed 3D coordinates (each camera sees 6 to 10 of them) and a
//! checkerboard calibration of each camera.

use std::{collections::BTreeMap, io::Read};

use ads_webasm::components::{MaybeCsvData, parse_csv};
use braid_april_cal::*;
use braid_apriltag_types::AprilTagCoords2D;

use opencv_ros_camera::NamedIntrinsicParameters;

mod common;

// The same file as the braid-april-cal-cli test uses.
const FNAME: &str = "braid-april-cal-test-data.zip";
const SHA256SUM: &str = "7f6992079af987c668ea09f86500ebadb5f76cb1a0182aa08f8788304cdba565";
const URL_BASE: &str = "https://strawlab-cdn.com/assets";
const DIR: &str = "braid-april-cal-test-data";

/// The camera that sees only 6 of the surveyed tags.
const SIX_POINT_CAM: &str = "Basler-40454395";

struct Data2025 {
    cal_data: CalData,
    checkerboard: BTreeMap<String, NamedIntrinsicParameters<f64>>,
}

fn load() -> Data2025 {
    let local_fname = format!("scratch/{FNAME}");
    download_verify::download_verify(
        &format!("{URL_BASE}/{FNAME}"),
        &local_fname,
        &download_verify::Hash::Sha256(SHA256SUM.into()),
    )
    .unwrap();
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&local_fname).unwrap()).unwrap();
    let mut read = |name: &str| {
        let mut buf = Vec::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_end(&mut buf)
            .unwrap();
        buf
    };

    let coords = read(&format!("{DIR}/3d-fiducial-coords.csv"));
    let fiducial_3d_coords = match parse_csv::<Fiducial3DCoords>("3d.csv".into(), &coords) {
        MaybeCsvData::Valid(data) => data.rows().to_vec(),
        _ => panic!("failed parsing 3D coordinates"),
    };

    let detection_files = [
        "apriltags20250219_155854.798937790_Basler-40290624.csv",
        "apriltags20250219_155910.656252157_Basler-40290626.csv",
        "apriltags20250219_155929.113621846_Basler-40311076.csv",
        "apriltags20250219_155949.322275786_Basler-40423939.csv",
        "apriltags20250219_160800.056833653_Basler-40454395.csv",
    ];
    let mut per_camera_2d = BTreeMap::new();
    let mut checkerboard = BTreeMap::new();
    for fname in detection_files {
        let buf = read(&format!("{DIR}/{fname}"));
        let (cfg, rows) = match parse_csv::<AprilTagCoords2D>(fname.into(), &buf) {
            MaybeCsvData::Valid(csv_data) => (
                get_apriltag_cfg(csv_data.raw_buf()).unwrap(),
                csv_data.rows().to_vec(),
            ),
            _ => panic!("failed parsing {fname}"),
        };
        let yaml = read(&format!("{DIR}/intrinsics/{}.yaml", cfg.camera_name));
        let mut intrinsics: NamedIntrinsicParameters<f64> =
            opencv_ros_camera::from_ros_yaml(yaml.as_slice()).unwrap();
        intrinsics.name = cfg.camera_name.clone();
        checkerboard.insert(cfg.camera_name.clone(), intrinsics);
        per_camera_2d.insert(cfg.camera_name.clone(), (cfg, rows));
    }

    Data2025 {
        cal_data: CalData {
            fiducial_3d_coords,
            per_camera_2d,
            known_good_intrinsics: None,
        },
        checkerboard,
    }
}

#[test]
fn known_intrinsics() {
    let Data2025 {
        mut cal_data,
        checkerboard,
    } = load();
    cal_data.known_good_intrinsics = Some(checkerboard.clone());
    let cal_result = run_sqpnp_or_dlt(&cal_data).unwrap();
    assert_eq!(cal_result.cam_system.cams_by_name().len(), 5);

    for (cam_name, cam) in cal_result.cam_system.cams_by_name() {
        let reproj = cal_result.mean_reproj_dist[cam_name];
        let cc = cam.extrinsics().camcenter();
        println!(
            "{cam_name}: {} points, mean reprojection distance {reproj:.2} pixels, camera center {:.3} {:.3} {:.3}",
            cal_result.points[cam_name].len(),
            cc.x,
            cc.y,
            cc.z
        );
        // The checkerboard intrinsics are used unchanged.
        assert_eq!(cam.intrinsics(), &checkerboard[cam_name].intrinsics);
        assert!(reproj < 6.0, "{cam_name}: {reproj}");
    }

    let dists = common::reconstruction_errors(&cal_result);
    let mean = dists.iter().sum::<f64>() / dists.len() as f64;
    println!(
        "mean 3D reconstruction error of {} points: {mean:.4}",
        dists.len()
    );
    assert!(dists.len() >= 10);
    // 0.019 (meters) when this test was written.
    assert!(mean < 0.03);
}

/// Without known intrinsics, the 6 to 10 points per camera are too few to fit
/// lens distortion, so the calibration is poor. This test documents that and
/// that the camera with 6 points gets an error that names it.
#[test]
fn without_intrinsics() {
    let Data2025 {
        cal_data,
        checkerboard,
    } = load();

    for (cam_name, per_cam) in cal_data.per_camera_2d.iter() {
        let one_cam = CalData {
            fiducial_3d_coords: cal_data.fiducial_3d_coords.clone(),
            per_camera_2d: [(cam_name.clone(), per_cam.clone())].into(),
            known_good_intrinsics: None,
        };
        match run_sqpnp_or_dlt(&one_cam) {
            Ok(cal_result) => {
                let cam = cal_result.cam_system.cam_by_name(cam_name).unwrap();
                let i = cam.intrinsics();
                let cb = &checkerboard[cam_name].intrinsics;
                println!(
                    "{cam_name}: {} points, mean reprojection distance {:.2} pixels; \
                    f {:.0} (checkerboard {:.0}), c ({:.0}, {:.0}) (checkerboard ({:.0}, {:.0}))",
                    cal_result.points[cam_name].len(),
                    cal_result.mean_reproj_dist[cam_name],
                    i.fx(),
                    cb.fx(),
                    i.cx(),
                    i.cy(),
                    cb.cx(),
                    cb.cy(),
                );
                assert_ne!(cam_name, SIX_POINT_CAM);
                assert_eq!(i.skew(), 0.0);
                assert_eq!(i.fx(), i.fy());
            }
            Err(err) => {
                println!("{cam_name}: {err}");
                assert_eq!(cam_name, SIX_POINT_CAM);
                assert_eq!(err.cam_name.as_deref(), Some(SIX_POINT_CAM));
                assert!(err.msg.contains(SIX_POINT_CAM), "{err}");
                assert!(err.msg.contains("DLT gave a non-physical camera"), "{err}");
                assert!(err.msg.contains("from 6 AprilTags"), "{err}");
            }
        }
    }
}
