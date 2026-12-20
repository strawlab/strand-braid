// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write;

use eyre::{Result, ensure, eyre};
use nalgebra::{Point2, Point3, Vector3};

use braid_mvg::{Camera, DistortedPixel};
use braidz_parser::BraidzArchive;

use super::{Point, Projection, View};
use crate::{OutputConfig, braidz_iter::as_ros_camid};

#[derive(Clone)]
struct Frustum {
    panel: Option<usize>,
    center: Point3<f64>,
    /// The back-projected ray of each image corner, with its depth along the
    /// optical axis.
    corner_rays: [(Vector3<f64>, f64); 4],
}

impl Frustum {
    fn new(cam: &Camera<f64>, panel: Option<usize>) -> Result<Self> {
        let center = cam.extrinsics().camcenter();
        let forward = cam.extrinsics().forward();
        let w = cam.width() as f64;
        let h = cam.height() as f64;
        let mut corner_rays = [(Vector3::zeros(), 0.); 4];
        for (corner, (x, y)) in corner_rays
            .iter_mut()
            .zip([(0., 0.), (w, 0.), (w, h), (0., h)])
        {
            let pixel = DistortedPixel {
                coords: Point2::new(x, y),
            };
            let ray = cam
                .project_distorted_pixel_to_3d_with_dist(&pixel, 1.)
                .coords
                - center;
            let depth = forward.dot(&ray);
            ensure!(
                depth > 0.,
                "Camera corner does not project in front of the camera"
            );
            *corner = (ray, depth);
        }
        Ok(Self {
            panel,
            center: *center,
            corner_rays,
        })
    }

    fn center(&self, projection: &Projection) -> Point {
        projection.project(self.center.coords.into())
    }

    /// Intersect the four corner rays with the plane `depth` metres in front
    /// of the optical center, perpendicular to the axis.
    fn corners(&self, projection: &Projection, depth: f64) -> [Point; 4] {
        self.corner_rays.map(|(ray, ray_depth)| {
            projection.project((self.center + ray * (depth / ray_depth)).coords.into())
        })
    }
}

#[derive(Clone)]
pub(crate) struct CameraRig {
    cameras: Vec<Frustum>,
}

impl CameraRig {
    pub fn from_archive(
        outputs: &[OutputConfig],
        archive: Option<&mut BraidzArchive<impl std::io::Read + std::io::Seek>>,
        names: &[String],
    ) -> Result<Option<Self>> {
        let mut panels = outputs.iter().filter_map(|out| match out {
            OutputConfig::Video(v) => v.video_options.arena.as_ref(),
            _ => None,
        });
        if !panels.any(|a| a.show_cameras) {
            return Ok(None);
        }
        let archive = archive.ok_or_else(|| eyre!("Camera views require input_braidz"))?;
        let calibration = archive
            .calibration_info
            .as_ref()
            .ok_or_else(|| eyre!("Camera views require a BRAIDZ calibration"))?;
        let mut cameras = Vec::new();
        for (name, cam) in calibration.cameras.cams_by_name() {
            let same = |id: &str| id == name || as_ros_camid(id) == as_ros_camid(name);
            cameras.push(Frustum::new(cam, names.iter().position(|id| same(id)))?);
        }
        Ok(Some(Self { cameras }))
    }

    pub(super) fn bounds(
        &self,
        projection: &Projection,
        frustum_depth: f64,
    ) -> impl Iterator<Item = Point> {
        self.cameras.iter().flat_map(move |c| {
            std::iter::once(c.center(projection)).chain(c.corners(projection, frustum_depth))
        })
    }

    pub(super) fn draw_cameras(&self, svg: &mut String, view: &View, frustum_depth: f64) {
        for cam in &self.cameras {
            let color = if cam.panel.is_some() {
                "#ffcf66"
            } else {
                "#a0b7d0"
            };
            let [x, y] = view.pixel(cam.center(&view.projection));
            let mut outline = String::new();
            for p in cam.corners(&view.projection, frustum_depth) {
                let [u, v] = view.pixel(p);
                write!(outline, "{u:.1},{v:.1} ").unwrap();
                write!(
                    svg,
                    r#"<path d="M{x},{y}L{u},{v}" stroke="{color}" stroke-width="3"/>"#
                )
                .unwrap();
            }
            write!(svg,r#"<polygon points="{outline}" fill="{color}" fill-opacity="0.15" stroke="{color}" stroke-width="3"/>"#).unwrap();
            write!(
                svg,
                r#"<rect x="{}" y="{}" width="54" height="44" rx="8" fill="{color}"/>"#,
                x - 27.,
                y - 22.
            )
            .unwrap();
            if let Some(panel) = cam.panel {
                write!(svg, r##"<text x="{x}" y="{}" text-anchor="middle" font-family="DejaVu Sans, Arial, sans-serif" font-size="36" font-weight="bold" fill="#142d50">{}</text>"##, y+13.,panel+1).unwrap();
            } else {
                write!(
                    svg,
                    r##"<circle cx="{x}" cy="{y}" r="11" fill="#142d50"/>"##
                )
                .unwrap();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> View {
        let options: crate::config::ArenaOptions = toml::from_str(r#"stl = "arena.stl""#).unwrap();
        View {
            projection: Projection::new(&options),
            origin: [0., 0.],
            scale: 1.,
        }
    }

    #[test]
    fn calibrated_frustum_corners_and_panel_highlight() -> Result<()> {
        let camera = Camera::default();
        let frustum = Frustum::new(&camera, Some(0))?;
        let pose = camera.extrinsics();
        // The default 640x480 pinhole camera has a focal length of 1000 px.
        let corner = pose.camcenter() + pose.forward().as_ref() * 0.15
            - pose.right().as_ref() * 0.048
            + pose.up().as_ref() * 0.036;
        let view = view();
        let expected = view.projection.project(corner.coords.into());
        for (x, y) in frustum.corners(&view.projection, 0.15)[0]
            .into_iter()
            .zip(expected)
        {
            assert!((x - y).abs() < 1e-8);
        }
        let rig = CameraRig {
            cameras: vec![frustum, Frustum::new(&camera, None)?],
        };
        let mut svg = String::new();
        rig.draw_cameras(&mut svg, &view, 0.15);
        assert_eq!(svg.matches("<polygon").count(), 2);
        assert!(svg.contains(">1</text>"));
        assert_eq!(svg.matches("<text").count(), 1);
        Ok(())
    }
}
