// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{fmt::Write, sync::Arc};

use eyre::{Result, ensure, eyre};
use nalgebra::{Point2, Point3, Vector3};

use braid_mvg::{Camera, DistortedPixel};
use braid_types::{CamNum, DataAssocRow, KalmanEstimatesRow};
use braidz_parser::BraidzArchive;

use super::{Point, Projection, View};
use crate::{OutputConfig, braidz_iter::as_ros_camid};

#[derive(Clone)]
struct Frustum {
    number: Option<CamNum>,
    panel: Option<usize>,
    center: Point3<f64>,
    /// The back-projected ray of each image corner, with its depth along the
    /// optical axis.
    corner_rays: [(Vector3<f64>, f64); 4],
}

impl Frustum {
    fn new(cam: &Camera<f64>, number: Option<CamNum>, panel: Option<usize>) -> Result<Self> {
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
            number,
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
    associations: Arc<Vec<DataAssocRow>>,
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
        let rays = panels.clone().any(|a| a.show_rays_to_3d_object);
        if !rays && !panels.any(|a| a.show_cameras) {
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
            let number = archive.cam_info.camid2camn.get(name).copied().or_else(|| {
                archive
                    .cam_info
                    .camid2camn
                    .iter()
                    .find(|(id, _)| same(id))
                    .map(|(_, n)| *n)
            });
            cameras.push(Frustum::new(
                cam,
                number,
                names.iter().position(|id| same(id)),
            )?);
        }
        let mut associations = Vec::new();
        if rays {
            ensure!(
                calibration.water.is_none(),
                "Straight camera rays cannot represent refraction"
            );
            associations = archive.data_association.take().ok_or_else(|| {
                eyre!("show_rays_to_3d_object requires a BRAIDZ data association table")
            })?;
            associations.sort_unstable_by_key(|r| (r.frame, r.obj_id, r.cam_num));
        }
        Ok(Some(Self {
            cameras,
            associations: Arc::new(associations),
        }))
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

    pub(super) fn draw_rays_to_3d_object(
        &self,
        svg: &mut String,
        view: &View,
        row: &KalmanEstimatesRow,
        [x, y]: Point,
        color: &str,
    ) {
        for cam in &self.cameras {
            let Some(number) = cam.number else { continue };
            let key = (row.frame, row.obj_id, number);
            if self
                .associations
                .binary_search_by_key(&key, |r| (r.frame, r.obj_id, r.cam_num))
                .is_err()
            {
                continue;
            }
            let [u, v] = view.pixel(cam.center(&view.projection));
            write!(svg,r#"<path d="M{u},{v}L{x},{y}" stroke="{color}" stroke-width="3" stroke-opacity="0.65"/>"#).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use braid_types::SyncFno;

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
        let frustum = Frustum::new(&camera, Some(CamNum(2)), Some(0))?;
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
            cameras: vec![frustum, Frustum::new(&camera, Some(CamNum(3)), None)?],
            associations: Arc::default(),
        };
        let mut svg = String::new();
        rig.draw_cameras(&mut svg, &view, 0.15);
        assert_eq!(svg.matches("<polygon").count(), 2);
        assert!(svg.contains(">1</text>"));
        assert_eq!(svg.matches("<text").count(), 1);
        Ok(())
    }

    #[test]
    fn rays_to_3d_object_are_opt_in() -> Result<()> {
        let stl = r#"stl = "arena.stl""#;
        let defaults: crate::config::ArenaOptions = toml::from_str(stl)?;
        assert!(!defaults.show_rays_to_3d_object);
        let enabled: crate::config::ArenaOptions =
            toml::from_str(&format!("{stl}\nshow_rays_to_3d_object = true"))?;
        assert!(enabled.show_rays_to_3d_object);
        Ok(())
    }

    #[test]
    fn rays_require_matching_frame_object_and_camera() -> Result<()> {
        let csv = "obj_id,frame,timestamp,x,y,z,xvel,yvel,zvel,P00,P01,P02,P11,P12,P22,P33,P44,P55\n8,1,1.0,0.2,0.1,0,0,0,0,0,0,0,0,0,0,0,0,0\n";
        let row: KalmanEstimatesRow = csv::Reader::from_reader(csv.as_bytes())
            .deserialize()
            .next()
            .unwrap()?;
        let mut rig = CameraRig {
            cameras: vec![Frustum::new(&Camera::default(), Some(CamNum(3)), None)?],
            associations: Arc::default(),
        };
        for (frame, obj_id, cam, expected) in
            [(1, 8, 3, 1), (2, 8, 3, 0), (1, 9, 3, 0), (1, 8, 4, 0)]
        {
            rig.associations = Arc::new(vec![DataAssocRow {
                frame: SyncFno(frame),
                obj_id,
                cam_num: CamNum(cam),
                pt_idx: 0,
            }]);
            let mut svg = String::new();
            rig.draw_rays_to_3d_object(&mut svg, &view(), &row, [1., 2.], "white");
            assert_eq!(svg.matches("<path").count(), expected);
        }
        Ok(())
    }
}
