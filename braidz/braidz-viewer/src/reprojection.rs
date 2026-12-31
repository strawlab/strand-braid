// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reprojection of 3D tracks into a camera image, for plotting.

use opencv_ros_camera::{TermCriteria, UndistortedPixels};

use braid_mvg::{Camera, PointWorldFrame};
use braid_types::KalmanEstimatesRow;

/// The most that undistorting a projected pixel may miss the pixel it was
/// distorted from, in pixels, for the projection to be accepted.
const ROUND_TRIP_TOLERANCE: f64 = 0.5;

/// The distorted pixel at which `cam` images `pt`, or `None` if `pt` is not in
/// its image.
///
/// A point is imaged if it is in front of the camera and projects inside the
/// image. The lens distortion model is only meaningful over the image, though:
/// far outside the field of view a radial polynomial folds back and can place
/// a point inside the image again. Such projections are rejected by requiring
/// that undistorting the projected pixel recovers the pixel it came from.
pub fn imaged_at(cam: &Camera<f64>, pt: &PointWorldFrame<f64>) -> Option<[f64; 2]> {
    let extrinsics = cam.extrinsics();
    let depth = extrinsics
        .forward()
        .dot(&(pt.coords - extrinsics.camcenter()));
    if depth <= 0.0 {
        return None;
    }

    let undistorted: UndistortedPixels<_, _, _> = (&cam.project_3d_to_pixel(pt)).into();
    let intrinsics = cam.intrinsics();
    let distorted = intrinsics.distort(&undistorted);
    let (x, y) = (distorted.data[(0, 0)], distorted.data[(0, 1)]);
    let in_image =
        (0.0..=cam.width() as f64).contains(&x) && (0.0..=cam.height() as f64).contains(&y);
    if !in_image {
        return None;
    }

    let round_trip = intrinsics.undistort_ext(
        &distorted,
        TermCriteria::MaxIterOrEps {
            max_iter: 50,
            eps: 1e-3,
        },
    );
    ((round_trip.data - undistorted.data).norm() <= ROUND_TRIP_TOLERANCE).then_some([x, y])
}

/// 3D tracks as seen by one camera: parallel arrays, one entry per plotted
/// sample.
///
/// A NaN entry in `xs` and `ys` separates runs of samples which must not be
/// joined by a line.
#[derive(Default)]
pub struct ReprojectedTracks {
    pub frames: Vec<f64>,
    pub xs: Vec<f32>,
    pub ys: Vec<f32>,
    pub obj_ids: Vec<u32>,
}

impl ReprojectedTracks {
    fn push_break(&mut self) {
        if self.xs.last().is_some_and(|x| !x.is_nan()) {
            // The frame and object of a break are never shown.
            self.frames.push(f64::NAN);
            self.xs.push(f32::NAN);
            self.ys.push(f32::NAN);
            self.obj_ids.push(0);
        }
    }
}

/// Reproject `tracks` (the rows of each object, in frame order) into `cam`.
///
/// Each run of consecutive frames in which an object is in the image of `cam`
/// becomes one unbroken run in the result.
pub fn reproject_tracks<'a>(
    cam: &Camera<f64>,
    tracks: impl IntoIterator<Item = &'a Vec<&'a KalmanEstimatesRow>>,
) -> ReprojectedTracks {
    let mut result = ReprojectedTracks::default();
    for rows in tracks {
        result.push_break();
        let mut prev_frame = None;
        for row in rows {
            let frame = row.frame.0;
            if prev_frame.is_some_and(|prev| frame != prev + 1) {
                result.push_break();
            }
            prev_frame = Some(frame);

            let pt = PointWorldFrame {
                coords: nalgebra::Point3::new(row.x, row.y, row.z),
            };
            match imaged_at(cam, &pt) {
                Some([x, y]) => {
                    result.frames.push(frame as f64);
                    result.xs.push(x as f32);
                    result.ys.push(y as f32);
                    result.obj_ids.push(row.obj_id);
                }
                None => result.push_break(),
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use nalgebra::{Point3, Vector5};
    use opencv_ros_camera::{Distortion, RosOpenCvIntrinsics};

    use braid_mvg::extrinsics::make_default_extrinsics;

    use super::*;

    const WIDTH: usize = 640;
    const HEIGHT: usize = 480;

    /// A camera with the given first radial distortion term. Its center is
    /// [`CENTER`] and it looks along world +Z, with world +X to the right in
    /// the image.
    fn camera(k1: f64) -> Camera<f64> {
        let distortion = Distortion::plumb_bob(Vector5::new(k1, 0.0, 0.0, 0.0, 0.0));
        let intrinsics = RosOpenCvIntrinsics::from_params_with_distortion(
            300.0, 300.0, 320.0, 240.0, distortion,
        );
        Camera::new(WIDTH, HEIGHT, make_default_extrinsics(), intrinsics).unwrap()
    }

    /// The camera center of [`make_default_extrinsics`].
    const CENTER: [f64; 3] = [1.0, 2.0, 3.0];

    /// A world point given relative to the camera center: `right` and `down`
    /// in the image, and `forward` along the optical axis.
    fn point(right: f64, down: f64, forward: f64) -> PointWorldFrame<f64> {
        PointWorldFrame {
            coords: Point3::new(CENTER[0] + right, CENTER[1] + down, CENTER[2] + forward),
        }
    }

    fn row(obj_id: u32, frame: u64, pt: &PointWorldFrame<f64>) -> KalmanEstimatesRow {
        KalmanEstimatesRow {
            obj_id,
            frame: frame.into(),
            timestamp: None,
            x: pt.coords.x,
            y: pt.coords.y,
            z: pt.coords.z,
            xvel: 0.0,
            yvel: 0.0,
            zvel: 0.0,
            P00: 0.0,
            P01: 0.0,
            P02: 0.0,
            P11: 0.0,
            P12: 0.0,
            P22: 0.0,
            P33: 0.0,
            P44: 0.0,
            P55: 0.0,
        }
    }

    #[test]
    fn point_on_axis_is_imaged_at_principal_point() {
        let [x, y] = imaged_at(&camera(-0.3), &point(0.0, 0.0, 2.0)).unwrap();
        assert!((x - 320.0).abs() < 1e-9 && (y - 240.0).abs() < 1e-9);
    }

    #[test]
    fn imaged_pixel_is_the_distorted_projection() {
        let cam = camera(-0.3);
        let pt = point(0.5, -0.3, 2.0);
        let expected = cam.project_3d_to_distorted_pixel(&pt).coords;
        let [x, y] = imaged_at(&cam, &pt).unwrap();
        assert!((x - expected.x).abs() < 1e-9 && (y - expected.y).abs() < 1e-9);
    }

    #[test]
    fn point_behind_camera_is_not_imaged() {
        let cam = camera(0.0);
        let pt = point(0.0, 0.0, -2.0);
        // The pinhole projection alone cannot tell front from back.
        let naive = cam.project_3d_to_distorted_pixel(&pt).coords;
        assert!((naive.x - 320.0).abs() < 1e-9 && (naive.y - 240.0).abs() < 1e-9);
        assert_eq!(imaged_at(&cam, &pt), None);
    }

    #[test]
    fn point_outside_image_is_not_imaged() {
        assert_eq!(imaged_at(&camera(0.0), &point(5.0, 0.0, 1.0)), None);
    }

    #[test]
    fn projection_folded_back_into_image_is_not_imaged() {
        let cam = camera(-0.3);
        // 60 degrees off axis: well outside the field of view of this camera,
        // and beyond the radius at which its distortion polynomial turns over.
        let pt = point(3.0_f64.sqrt(), 0.0, 1.0);
        let naive = cam.project_3d_to_distorted_pixel(&pt).coords;
        assert!(
            (0.0..=WIDTH as f64).contains(&naive.x) && (0.0..=HEIGHT as f64).contains(&naive.y)
        );
        assert_eq!(imaged_at(&cam, &pt), None);
    }

    #[test]
    fn tracks_break_between_objects_and_where_not_imaged() {
        let cam = camera(0.0);
        let seen = point(0.0, 0.0, 2.0);
        let unseen = point(0.0, 0.0, -2.0);
        let rows = [
            row(1, 10, &seen),
            row(1, 11, &seen),
            row(1, 12, &unseen),
            row(1, 13, &seen),
            // A missing frame.
            row(1, 15, &seen),
            row(2, 12, &seen),
        ];
        let obj1: Vec<_> = rows[..5].iter().collect();
        let obj2: Vec<_> = rows[5..].iter().collect();

        let result = reproject_tracks(&cam, [&obj1, &obj2]);

        let frames: Vec<Option<u64>> = result
            .frames
            .iter()
            .map(|f| (!f.is_nan()).then_some(*f as u64))
            .collect();
        assert_eq!(
            frames,
            [
                Some(10),
                Some(11),
                None,
                Some(13),
                None,
                Some(15),
                None,
                Some(12)
            ]
        );
        assert_eq!(result.obj_ids, [1, 1, 0, 1, 0, 1, 0, 2]);
        for ((frame, x), y) in result.frames.iter().zip(&result.xs).zip(&result.ys) {
            assert_eq!(frame.is_nan(), x.is_nan());
            assert_eq!(frame.is_nan(), y.is_nan());
        }
    }
}
