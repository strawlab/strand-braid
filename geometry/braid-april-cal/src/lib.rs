// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet};

use opencv_ros_camera::NamedIntrinsicParameters;
use serde::{Deserialize, Serialize};

use nalgebra::{
    RealField,
    geometry::{Point2, Point3},
};

use apriltag_detection_writer::AprilConfig;
use braid_apriltag_types::AprilTagCoords2D;
use bundle_adj::{BundleAdjuster, CameraModelType};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AprilTagCorrespondingPoint<R: RealField> {
    pub id: i32,
    /// the location of the point in 3D world coordinates
    pub object_point: [R; 3],
    /// the location of the point in 2D pixel coordinates
    pub image_point: [R; 2],
}

impl<R: RealField> From<AprilTagCorrespondingPoint<R>> for dlt::CorrespondingPoint<R> {
    fn from(val: AprilTagCorrespondingPoint<R>) -> Self {
        dlt::CorrespondingPoint {
            object_point: val.object_point,
            image_point: val.image_point,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MyError {
    pub cam_name: Option<String>,
    pub msg: String,
}

impl MyError {
    pub fn new(msg: String) -> Self {
        Self {
            cam_name: None,
            msg,
        }
    }
}

impl std::error::Error for MyError {}

impl From<std::io::Error> for MyError {
    fn from(orig: std::io::Error) -> MyError {
        MyError::new(format!("std::io::Error: {}", orig))
    }
}

impl From<strand_yaml::Error> for MyError {
    fn from(orig: strand_yaml::Error) -> MyError {
        MyError::new(format!("strand_yaml::Error: {}", orig))
    }
}

impl From<serde_json::Error> for MyError {
    fn from(orig: serde_json::Error) -> MyError {
        MyError::new(format!("serde_json::Error: {}", orig))
    }
}

impl From<braid_mvg::MvgError> for MyError {
    fn from(orig: braid_mvg::MvgError) -> MyError {
        MyError::new(format!("braid_mvg::MvgError: {}", orig))
    }
}

impl From<std::string::FromUtf8Error> for MyError {
    fn from(orig: std::string::FromUtf8Error) -> MyError {
        MyError::new(format!("FromUtf8Error: {}", orig))
    }
}

impl std::fmt::Display for MyError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}", self.msg)
    }
}
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Fiducial3DCoords {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub fn get_apriltag_cfg<R: std::io::Read>(rdr: R) -> Result<AprilConfig, MyError> {
    use std::io::BufRead;
    let buf_reader = std::io::BufReader::new(rdr);

    enum ReaderState {
        JustStarted,
        InYaml(Vec<String>),
    }

    let mut state = ReaderState::JustStarted;
    for line in buf_reader.lines() {
        let line = line?;
        match state {
            ReaderState::JustStarted => {
                if !line.starts_with("# ") {
                    return Err(MyError::new("No YAML config at start of file".into()));
                }
                if line == "# -- start of yaml config --" {
                    state = ReaderState::InYaml(Vec::new());
                }
            }
            ReaderState::InYaml(ref mut yaml_lines) => {
                if let Some(cleaned) = line.strip_prefix("# ") {
                    if cleaned == "-- end of yaml config --" {
                        break;
                    }
                    yaml_lines.push(cleaned.to_string());
                } else {
                    return Err(MyError::new(
                        "YAML section started but never finished".into(),
                    ));
                }
            }
        }
    }
    if let ReaderState::InYaml(yaml_lines) = state {
        let mut yaml_buf: Vec<u8> = Vec::new();
        for line in yaml_lines {
            yaml_buf.extend(line.as_bytes());
            yaml_buf.push(b'\n');
        }
        let cfg: AprilConfig = strand_yaml::from_reader(yaml_buf.as_slice())?;
        Ok(cfg)
    } else {
        Err(MyError::new(
            "YAML section started but never finished".into(),
        ))
    }
}

pub struct CalData {
    pub fiducial_3d_coords: Vec<Fiducial3DCoords>,
    pub per_camera_2d: BTreeMap<String, (AprilConfig, Vec<AprilTagCoords2D>)>,
    pub known_good_intrinsics: Option<BTreeMap<String, NamedIntrinsicParameters<f64>>>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct CalibrationResult {
    pub cam_system: braid_mvg::MultiCameraSystem<f64>,
    pub mean_reproj_dist: BTreeMap<String, f64>,
    pub points: BTreeMap<String, Vec<AprilTagCorrespondingPoint<f64>>>,
}

impl CalibrationResult {
    pub fn to_flydra_xml(&self) -> Result<String, MyError> {
        let flydra_cal =
            flydra_mvg::FlydraMultiCameraSystem::<f64>::from_system(self.cam_system.clone(), None);

        let mut xml_buf: Vec<u8> = Vec::new();
        flydra_cal
            .to_flydra_xml(&mut xml_buf)
            .expect("to_flydra_xml");
        let xml_str = String::from_utf8(xml_buf)?;
        Ok(xml_str)
    }

    pub fn to_pymvg_json(&self) -> Result<Vec<u8>, MyError> {
        let sys = self.cam_system.to_pymvg().unwrap();
        Ok(serde_json::to_vec_pretty(&sys)?)
    }
}

#[derive(Default, Debug)]
struct NoCorresp {
    #[expect(dead_code)]
    ids_3d: BTreeSet<u32>,
    ids_2d: BTreeSet<i32>,
}

fn gather_points_per_cam(
    object_points: &BTreeMap<u32, [f64; 3]>,
    cam_data: &[braid_apriltag_types::AprilTagCoords2D],
) -> Result<Vec<AprilTagCorrespondingPoint<f64>>, NoCorresp> {
    let ids_3d = object_points.keys().map(Clone::clone).collect();
    let mut err = NoCorresp {
        ids_3d,
        ids_2d: Default::default(),
    };

    // Iterate through all rows of detection data to collect all detections
    // per marker.
    let mut uv_per_id = BTreeMap::new();
    for row in cam_data {
        uv_per_id
            .entry(row.id as u32)
            .or_insert_with(Vec::new)
            .push((row.x, row.y)); // The (x,y) pixel coord of detection.
        err.ids_2d.insert(row.id);
    }

    let mut points = Vec::new();
    for (id, uv) in uv_per_id.iter() {
        // calculate mean (u,v) position
        let (sumu, sumv) = uv.iter().fold((0.0, 0.0), |accum, elem| {
            (accum.0 + elem.0, accum.1 + elem.1)
        });
        let u = sumu / uv.len() as f64;
        let v = sumv / uv.len() as f64;

        if let Some(from_csv) = object_points.get(id) {
            let object_point = *from_csv;
            let pt = AprilTagCorrespondingPoint {
                id: (*id).try_into().unwrap(),
                object_point,
                image_point: [u, v],
            };
            points.push(pt);
        }
    }

    if !points.is_empty() {
        Ok(points)
    } else {
        Err(err)
    }
}

struct CamSolution<'a> {
    final_cam: braid_mvg::Camera<f64>,
    points: &'a [AprilTagCorrespondingPoint<f64>],
}

fn dlt(
    cfg: &AprilConfig,
    points: &[dlt::CorrespondingPoint<f64>],
) -> Result<braid_mvg::Camera<f64>, MyError> {
    // Compute linear calibration here
    let epsilon = 1e-10;
    let dlt_pmat =
        dlt::dlt_corresponding(points, epsilon).map_err(|msg| MyError::new(msg.into()))?;

    let cam1 =
        braid_mvg::Camera::from_pmat(cfg.camera_width_pixels, cfg.camera_height_pixels, &dlt_pmat)?;
    let cam2 = cam1.flip().expect("flip camera");

    // take whichever camera points towards objects
    let linear_cam = if mean_forward(&cam1, points) > mean_forward(&cam2, points) {
        cam1
    } else {
        cam2
    };
    tracing::debug!(
        "DLT camera: relative skew (skew / fx) {:.2e}",
        linear_cam.relative_skew()
    );
    Ok(linear_cam)
}

/// put point in image coordinates into object coordinates
///
/// This assumes that the intrinsic parameter matrix is exactly
/// [ fx,  0, cx]
/// [  0, fy, cy]
/// [  0,  0,  1]
///
/// and that the distortion center is at (cx,cy).
fn normalize_point(
    intrinsics: &opencv_ros_camera::RosOpenCvIntrinsics<f64>,
    distorted: (f64, f64),
) -> (f64, f64) {
    let distorted =
        cam_geom::Pixels::new(nalgebra::Vector2::new(distorted.0, distorted.1).transpose());
    let undistorted = intrinsics.undistort(&distorted);
    let x = undistorted.data[(0, 0)];
    let y = undistorted.data[(0, 1)];
    let x = x - intrinsics.cx();
    let y = y - intrinsics.cy();
    let x = x / intrinsics.fx();
    let y = y / intrinsics.fy();
    (x, y)
}

fn run_sqpnp<'a>(
    points: &'a [AprilTagCorrespondingPoint<f64>],
    intrinsics: &NamedIntrinsicParameters<f64>,
) -> Result<CamSolution<'a>, MyError> {
    use glam::f32::{Vec2, Vec3};

    let p2ds: Vec<(f64, f64)> = points
        .iter()
        .map(|p| normalize_point(&intrinsics.intrinsics, (p.image_point[0], p.image_point[1])))
        .collect();
    let p2ds: Vec<Vec2> = p2ds
        .iter()
        .map(|p| Vec2::new(p.0 as f32, p.1 as f32))
        .collect();
    let p3ds: Vec<(f64, f64, f64)> = points
        .iter()
        .map(|p| (p.object_point[0], p.object_point[1], p.object_point[2]))
        .collect();
    let p3ds: Vec<Vec3> = p3ds
        .iter()
        .map(|p| Vec3::new(p.0 as f32, p.1 as f32, p.2 as f32))
        .collect();

    let mut solver = sqpnp::Solver::<sqpnp::DefaultParameters>::new();
    if solver.solve(&p3ds, &p2ds, None) {
        let solution = solver.best_solution().unwrap();
        let r = nalgebra::Matrix3::from_column_slice(
            &solution.rotation_matrix().as_dmat3().to_cols_array(),
        );
        let t = solution.translation();

        let extrin = {
            let rotation = nalgebra::UnitQuaternion::from_rotation_matrix(
                &nalgebra::Rotation3::from_matrix(&r),
            );
            let translation = nalgebra::Translation::from(nalgebra::Vector3::new(
                t.x as f64, t.y as f64, t.z as f64,
            ));
            let transform = nalgebra::Isometry3 {
                translation,
                rotation,
            };
            cam_geom::ExtrinsicParameters::from_pose(&transform)
        };

        let final_cam = braid_mvg::Camera::new(
            intrinsics.width,
            intrinsics.height,
            extrin,
            intrinsics.intrinsics.clone(),
        )
        .unwrap();

        Ok(CamSolution { final_cam, points })
    } else {
        Err(MyError::new("sqpnp failed to find solution".to_string()))
    }
}

/// Minimum number of points to fit lens distortion after DLT.
///
/// The camera model with distortion ([CameraModelType::OpenCV4]) has 13
/// parameters. Each point gives 2 residuals, so this asks for twice as many
/// residuals as parameters. With fewer points, the camera is fitted without
/// distortion.
const MIN_POINTS_FOR_DISTORTION: usize = 13;

/// Minimum number of points for DLT, which estimates the 11 degrees of freedom
/// of a projection matrix from 2 equations per point.
const MIN_POINTS_FOR_DLT: usize = 6;

/// Minimum ratio of the thinnest to the widest extent of the 3D points for DLT.
///
/// The extents are the standard deviations along the principal axes of the
/// points. DLT cannot calibrate a camera from coplanar (or collinear) points.
/// It degrades as the points approach a plane, but the restricted fit after it
/// still recovers the camera: with synthetic data (1 pixel noise) down to a
/// ratio of about 0.005. This threshold catches flat targets with some margin.
const MIN_NONPLANARITY_FOR_DLT: f64 = 0.01;

/// Ratio of the thinnest to the widest extent of a set of 3D points.
///
/// This is 0 for coplanar or collinear points and 1 for points spread equally
/// in all directions.
fn nonplanarity(points: &[AprilTagCorrespondingPoint<f64>]) -> f64 {
    let n = points.len() as f64;
    let mean = points.iter().fold(nalgebra::Vector3::zeros(), |acc, p| {
        acc + nalgebra::Vector3::from(p.object_point)
    }) / n;
    let cov = points.iter().fold(nalgebra::Matrix3::zeros(), |acc, p| {
        let d = nalgebra::Vector3::from(p.object_point) - mean;
        acc + d * d.transpose()
    }) / n;
    let eigenvalues = cov.symmetric_eigenvalues();
    let max = eigenvalues.max();
    if max <= 0.0 {
        return 0.0;
    }
    (eigenvalues.min().max(0.0) / max).sqrt()
}

/// Refine `cam` by restricted (zero-skew) camera estimation with `model_type`.
///
/// Returns the refined camera if its root mean square reprojection distance,
/// which the fit minimizes, is lower than that of `cam`; otherwise returns
/// `cam` itself.
fn refine(
    cam: braid_mvg::Camera<f64>,
    points: &[AprilTagCorrespondingPoint<f64>],
    model_type: CameraModelType,
) -> Result<braid_mvg::Camera<f64>, MyError> {
    let observed =
        nalgebra::Matrix2xX::from_iterator(points.len(), points.iter().flat_map(|p| p.image_point));
    let points3d = nalgebra::Matrix3xX::from_iterator(
        points.len(),
        points.iter().flat_map(|p| p.object_point),
    );
    let before = rms_reproj_dist(&cam, points);
    let (fitted, report) =
        BundleAdjuster::resection(observed, points3d, cam.as_ref().clone(), model_type)
            .map_err(|e| MyError::new(format!("restricted camera estimation: {e}")))?;
    let fitted = match braid_mvg::Camera::new(
        cam.width(),
        cam.height(),
        fitted.extrinsics().clone(),
        fitted.intrinsics().clone(),
    ) {
        Ok(fitted) => fitted,
        Err(e) => {
            // For example, when the fit diverged to non-finite parameters.
            tracing::warn!(
                "{model_type:?} fit gave an invalid camera ({:?}, {e}); keeping the previous camera",
                report.termination,
            );
            return Ok(cam);
        }
    };
    let after = rms_reproj_dist(&fitted, points);
    tracing::debug!(
        "{model_type:?} fit: {:?} after {} evaluations, RMS reprojection distance {before:.3} -> {after:.3} pixels",
        report.termination,
        report.number_of_evaluations,
    );
    if after < before {
        Ok(fitted)
    } else {
        tracing::warn!(
            "{model_type:?} fit did not improve the camera ({:?}, RMS reprojection distance {before:.3} -> {after:.3} pixels); keeping the previous camera",
            report.termination,
        );
        Ok(cam)
    }
}

fn rms_reproj_dist(
    cam: &braid_mvg::Camera<f64>,
    points: &[AprilTagCorrespondingPoint<f64>],
) -> f64 {
    let sum_sq: f64 = reproj_dists(cam, points).map(|d| d * d).sum();
    (sum_sq / points.len() as f64).sqrt()
}

/// Calibrate a camera without known intrinsics.
///
/// DLT gives a linear camera, which has skew. That camera only initializes a
/// restricted camera estimation: a Levenberg-Marquardt fit of a camera with
/// zero skew and square pixels (`fx == fy`) that minimizes the reprojection
/// error, first without distortion and then, given enough points, with 4
/// distortion terms (`k1, k2, p1, p2`).
///
/// Square pixels are a physical constraint for practically all cameras. A
/// separate `fx` and `fy` would also absorb errors in the 3D coordinates of the
/// tags, hiding them rather than showing them as reprojection error.
fn dlt_then_restricted_fit<'a>(
    cfg: &AprilConfig,
    points: &'a [AprilTagCorrespondingPoint<f64>],
) -> Result<CamSolution<'a>, MyError> {
    let n = points.len();
    let cam_error = |msg: String| MyError {
        cam_name: Some(cfg.camera_name.clone()),
        msg: format!("Camera \"{}\": {msg}", cfg.camera_name),
    };
    const ADVICE: &str = "Supply known-good intrinsics (e.g. from a checkerboard calibration), \
        with which 4 points in any arrangement suffice, or add AprilTags with known 3D \
        coordinates, spread through the volume.";
    let dlt_failure =
        format!("This happens when there are too few points or they are badly spread. {ADVICE}");

    if n < MIN_POINTS_FOR_DLT {
        return Err(cam_error(format!(
            "{n} AprilTags with known 3D coordinates were detected. Without known \
            intrinsics, the camera is calibrated by DLT, which needs at least \
            {MIN_POINTS_FOR_DLT} (and {MIN_POINTS_FOR_DISTORTION} to also fit lens \
            distortion). {ADVICE}"
        )));
    }

    let nonplanarity = nonplanarity(points);
    if nonplanarity < MIN_NONPLANARITY_FOR_DLT {
        return Err(cam_error(format!(
            "the 3D coordinates of its {n} AprilTags lie (nearly) in one plane \
            (thinnest / widest extent: {nonplanarity:.3}, minimum {MIN_NONPLANARITY_FOR_DLT}). \
            Without known intrinsics, the camera is calibrated by DLT, which needs points \
            that are not in one plane. {ADVICE}"
        )));
    }

    let dlt_points: Vec<_> = points.iter().map(|x| x.clone().into()).collect();
    let linear_cam = dlt(cfg, &dlt_points).map_err(|e| {
        cam_error(format!(
            "DLT failed with {n} AprilTags ({e}). {dlt_failure}"
        ))
    })?;

    // Drop skew and use the geometric mean focal length (keep everything
    // else) to initialize the restricted model.
    let i = linear_cam.intrinsics();
    if !(i.fx() > 0.0 && i.fy() > 0.0) {
        return Err(cam_error(format!(
            "DLT gave a non-physical camera (fx {:.0}, fy {:.0}) from {n} AprilTags. {dlt_failure}",
            i.fx(),
            i.fy(),
        )));
    }
    let f = (i.fx() * i.fy()).sqrt();
    let zero_skew = opencv_ros_camera::RosOpenCvIntrinsics::from_params(f, f, i.cx(), i.cy());
    let cam0 = braid_mvg::Camera::new(
        linear_cam.width(),
        linear_cam.height(),
        linear_cam.extrinsics().clone(),
        zero_skew,
    )
    .map_err(|e| cam_error(format!("invalid camera from DLT ({e}). {ADVICE}")))?;

    let mut cam = refine(cam0, points, CameraModelType::OpenCV0).map_err(|e| cam_error(e.msg))?;
    if n >= MIN_POINTS_FOR_DISTORTION {
        cam = refine(cam, points, CameraModelType::OpenCV4).map_err(|e| cam_error(e.msg))?;
    } else {
        tracing::info!(
            "Camera {}: {} points, fewer than the {MIN_POINTS_FOR_DISTORTION} needed to fit lens distortion; fitting without distortion.",
            cfg.camera_name,
            points.len(),
        );
    }

    Ok(CamSolution {
        final_cam: cam,
        points,
    })
}

pub fn run_sqpnp_or_dlt(src_data: &CalData) -> Result<CalibrationResult, MyError> {
    let mut object_points = BTreeMap::new();
    for row in src_data.fiducial_3d_coords.iter() {
        if object_points
            .insert(row.id, [row.x, row.y, row.z])
            .is_some()
        {
            return Err(MyError::new(format!(
                "multiple entries for ID {} in 3D data file",
                row.id
            )));
        }
    }

    let mut mean_reproj_dist = BTreeMap::new();
    let mut cams = BTreeMap::new();
    let mut cam_points = BTreeMap::new();

    if src_data.per_camera_2d.is_empty() {
        return Err(MyError::new("No camera has 2D detections.".to_string()));
    }

    for (cam_name, all_cam_data) in src_data.per_camera_2d.iter() {
        let (cfg, cam_data) = all_cam_data;
        assert_eq!(&cfg.camera_name, cam_name);

        let points = match gather_points_per_cam(&object_points, cam_data) {
            Ok(points) => points,
            Err(err) => {
                return Err(MyError {
                    cam_name: Some(cam_name.clone()),
                    msg: format!(
                        "Camera {cam_name}: no matching April Tags in 3D coords and 2D detections {err:?}"
                    ),
                });
            }
        };

        let sln = if let Some(kgi) = src_data.known_good_intrinsics.as_ref() {
            if points.len() < 4 {
                return Err(MyError {
                    cam_name: Some(cam_name.clone()),
                    msg: format!(
                        "For camera \"{cam_name}\": Need minimum 4 corresponding 3D and 2D points to run SQPnP."
                    ),
                });
            }
            let known_good_intrinsics = kgi.get(cam_name).unwrap();
            match run_sqpnp(&points, known_good_intrinsics) {
                Ok(sln) => sln,
                Err(my_error) => {
                    let corr_ids: Vec<_> = points.iter().map(|x| x.id).collect();
                    tracing::info!(
                        "for camera \"{cam_name}\": 3d and 2d corresponding point ids: {corr_ids:?}"
                    );
                    tracing::info!(
                        "for camera \"{cam_name}\": fx: {:.1}, fy: {:.1}, cx: {:.1}, cy: {:.1}, distortion: {:?}",
                        known_good_intrinsics.intrinsics.fx(),
                        known_good_intrinsics.intrinsics.fy(),
                        known_good_intrinsics.intrinsics.cx(),
                        known_good_intrinsics.intrinsics.cy(),
                        known_good_intrinsics.intrinsics.distortion(),
                    );
                    return Err(MyError {
                        cam_name: Some(cam_name.clone()),
                        msg: format!(
                            "While running run_sqpnp for camera \"{cam_name}\": {}. Check input 3d points, 2d points, and intrinsics.",
                            my_error.msg
                        ),
                    });
                }
            }
        } else {
            dlt_then_restricted_fit(cfg, &points)?
        };

        let CamSolution { final_cam, points } = sln;
        let mean_dist = compute_mean_reproj_dist(&final_cam, points);

        cams.insert(cam_name.clone(), final_cam);
        mean_reproj_dist.insert(cam_name.clone(), mean_dist);
        cam_points.insert(cam_name.clone(), points.to_vec());
    }

    let cam_system = braid_mvg::MultiCameraSystem::new(cams);

    Ok(CalibrationResult {
        cam_system,
        mean_reproj_dist,
        points: cam_points,
    })
}

/// Compute the mean reprojection distance.
pub fn compute_mean_reproj_dist(
    cam: &braid_mvg::Camera<f64>,
    points: &[AprilTagCorrespondingPoint<f64>],
) -> f64 {
    assert!(!points.is_empty());
    reproj_dists(cam, points).sum::<f64>() / points.len() as f64
}

/// The reprojection distance of each point.
fn reproj_dists<'a>(
    cam: &'a braid_mvg::Camera<f64>,
    points: &'a [AprilTagCorrespondingPoint<f64>],
) -> impl Iterator<Item = f64> + 'a {
    points.iter().map(|pt| {
        let world_pt = braid_mvg::PointWorldFrame {
            coords: Point3::from_slice(&pt.object_point),
        };
        let image_point = Point2::from_slice(&pt.image_point);
        let projected_pixel = cam.project_3d_to_distorted_pixel(&world_pt);
        nalgebra::distance(&projected_pixel.coords, &image_point)
    })
}

fn mean_forward(cam: &braid_mvg::Camera<f64>, pts: &[dlt::CorrespondingPoint<f64>]) -> f64 {
    use braid_mvg::PointWorldFrame;
    let mut accum = 0.0;
    for pt in pts {
        let o = pt.object_point;
        let world_pt = PointWorldFrame {
            coords: Point3::from_slice(&o),
        };

        let wc2b: cam_geom::Points<_, _, nalgebra::U1, _> = (&world_pt).into();
        let cam_pt = cam.extrinsics().world_to_camera(&wc2b);
        let cam_dist = cam_pt.data[(0, 2)];
        accum += cam_dist;
    }
    accum / pts.len() as f64
}

#[cfg(test)]
mod test {
    use super::*;

    const WIDTH: usize = 1280;
    const HEIGHT: usize = 1024;

    fn cfg() -> AprilConfig {
        let header = format!(
            "# -- start of yaml config --\n\
            # created_at: 2026-12-18T00:00:00+00:00\n\
            # camera_name: synthetic\n\
            # camera_width_pixels: {WIDTH}\n\
            # camera_height_pixels: {HEIGHT}\n\
            # -- end of yaml config --\n"
        );
        get_apriltag_cfg(header.as_bytes()).unwrap()
    }

    /// A camera with zero skew, square pixels and lens distortion.
    fn true_cam() -> braid_mvg::Camera<f64> {
        let distortion = opencv_ros_camera::Distortion::plumb_bob(nalgebra::Vector5::new(
            -0.2, 0.05, 0.001, -0.002, 0.0,
        ));
        let intrinsics = opencv_ros_camera::RosOpenCvIntrinsics::from_params_with_distortion(
            1000.0, 1000.0, 650.0, 500.0, distortion,
        );
        let extrinsics = cam_geom::ExtrinsicParameters::from_view(
            &nalgebra::Vector3::new(0.5, -3.0, 1.5),
            &nalgebra::Vector3::new(0.0, 0.0, 0.0),
            &nalgebra::Unit::new_normalize(nalgebra::Vector3::new(0.0, 0.0, 1.0)),
        );
        braid_mvg::Camera::new(WIDTH, HEIGHT, extrinsics, intrinsics).unwrap()
    }

    /// Deterministic pseudo-random numbers in [-0.5, 0.5).
    fn uniform(state: &mut u64) -> f64 {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (*state >> 11) as f64 / (1u64 << 53) as f64 - 0.5
    }

    /// Project a jittered grid of points in 3 layers, `layer_step` apart, and
    /// add noise of `noise` pixels (uniform, peak-to-peak).
    fn synthetic_points(
        n_per_axis: usize,
        layer_step: f64,
        noise: f64,
    ) -> Vec<AprilTagCorrespondingPoint<f64>> {
        let cam = true_cam();
        let mut state = 12345;
        let mut points = Vec::new();
        let step = 3.0 / (n_per_axis - 1) as f64;
        for i in 0..n_per_axis {
            for j in 0..n_per_axis {
                for k in 0..3 {
                    let object_point = [
                        -1.5 + i as f64 * step + 0.05 * uniform(&mut state),
                        -1.5 + j as f64 * step + 0.05 * uniform(&mut state),
                        (k as f64 - 1.0) * layer_step,
                    ];
                    let world_pt = braid_mvg::PointWorldFrame {
                        coords: Point3::from_slice(&object_point),
                    };
                    let px = cam.project_3d_to_distorted_pixel(&world_pt).coords;
                    let id = points.len().try_into().unwrap();
                    points.push(AprilTagCorrespondingPoint {
                        id,
                        object_point,
                        image_point: [
                            px.x + noise * uniform(&mut state),
                            px.y + noise * uniform(&mut state),
                        ],
                    });
                }
            }
        }
        points
    }

    #[test]
    fn restricted_fit_recovers_zero_skew_camera() -> anyhow::Result<()> {
        let cfg = cfg();
        let points = synthetic_points(5, 0.6, 1.0);
        assert!(points.len() >= MIN_POINTS_FOR_DISTORTION);

        let dlt_points: Vec<_> = points.iter().map(|x| x.clone().into()).collect();
        let linear_cam = dlt(&cfg, &dlt_points)?;
        let dlt_dist = compute_mean_reproj_dist(&linear_cam, &points);

        let sln = dlt_then_restricted_fit(&cfg, &points)?;
        let cam = sln.final_cam;
        let dist = compute_mean_reproj_dist(&cam, &points);
        println!("mean reprojection distance: DLT {dlt_dist:.3}, restricted fit {dist:.3}");

        // Uniform noise of 1 pixel peak-to-peak per axis gives a mean distance
        // of about 0.38 pixels.
        assert!(dist < dlt_dist);
        assert!(dist < 0.5, "{dist}");

        let fit = cam.intrinsics();
        let truth = true_cam();
        let truth = truth.intrinsics();
        assert_eq!(fit.skew(), 0.0);
        approx::assert_relative_eq!(fit.fx(), truth.fx(), max_relative = 0.005);
        approx::assert_relative_eq!(fit.fy(), truth.fy(), max_relative = 0.005);
        approx::assert_abs_diff_eq!(fit.cx(), truth.cx(), epsilon = 5.0);
        approx::assert_abs_diff_eq!(fit.cy(), truth.cy(), epsilon = 5.0);
        let fit_d = fit.distortion().coefficients();
        let truth_d = truth.distortion().coefficients();
        approx::assert_abs_diff_eq!(fit_d[0], truth_d[0], epsilon = 0.01);
        approx::assert_abs_diff_eq!(fit_d[1], truth_d[1], epsilon = 0.02);
        approx::assert_abs_diff_eq!(fit_d[2], truth_d[2], epsilon = 0.002);
        approx::assert_abs_diff_eq!(fit_d[3], truth_d[3], epsilon = 0.002);
        approx::assert_abs_diff_eq!(fit_d[4], 0.0);
        approx::assert_abs_diff_eq!(
            cam.extrinsics().camcenter(),
            true_cam().extrinsics().camcenter(),
            epsilon = 0.01
        );
        Ok(())
    }

    #[test]
    fn nonplanarity_values() {
        let flat = synthetic_points(3, 0.0, 0.0);
        assert!(nonplanarity(&flat) < 1e-12);
        let line: Vec<_> = flat
            .iter()
            .map(|p| {
                let t = p.object_point[0];
                AprilTagCorrespondingPoint {
                    object_point: [t, 2.0 * t, -t],
                    ..p.clone()
                }
            })
            .collect();
        assert!(nonplanarity(&line) < 1e-12);
        let thick = synthetic_points(3, 0.6, 0.0);
        assert!(nonplanarity(&thick) > 0.3);
    }

    #[test]
    fn coplanar_points_are_refused() -> anyhow::Result<()> {
        let cfg = cfg();
        let thin = synthetic_points(5, 0.003, 1.0);
        let err = dlt_then_restricted_fit(&cfg, &thin).err().unwrap();
        assert!(err.msg.contains("one plane"), "{err}");
        assert_eq!(err.cam_name.as_deref(), Some("synthetic"));
        // Slightly thicker than the threshold still calibrates well.
        let ok = synthetic_points(5, 0.03, 1.0);
        let sln = dlt_then_restricted_fit(&cfg, &ok)?;
        assert!(compute_mean_reproj_dist(&sln.final_cam, &ok) < 0.5);
        Ok(())
    }

    #[test]
    fn too_few_points_are_refused() {
        let cfg = cfg();
        let points: Vec<_> = synthetic_points(2, 0.6, 1.0).into_iter().take(5).collect();
        let err = dlt_then_restricted_fit(&cfg, &points).err().unwrap();
        assert_eq!(err.cam_name.as_deref(), Some("synthetic"));
        assert!(err.msg.contains("needs at least 6"), "{err}");
    }

    #[test]
    fn few_points_fit_without_distortion() -> anyhow::Result<()> {
        let cfg = cfg();
        let points: Vec<_> = synthetic_points(2, 0.6, 1.0).into_iter().take(10).collect();
        assert!(points.len() < MIN_POINTS_FOR_DISTORTION);
        let sln = dlt_then_restricted_fit(&cfg, &points)?;
        let i = sln.final_cam.intrinsics();
        assert_eq!(i.skew(), 0.0);
        assert!(i.distortion().is_linear());
        Ok(())
    }
}
