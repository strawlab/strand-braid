// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, VecDeque},
    fmt::Write,
    fs::File,
};

use eyre::{Result, WrapErr, ensure};

mod cameras;
pub(crate) use cameras::CameraRig;

use crate::{
    BraidzFrameInfo,
    config::{ArenaOptions, VideoOutputOptions},
};

type Point = [f64; 2];

/// An orthographic view of the arena. See [`ArenaOptions`] for the angles.
struct Projection {
    sin_azimuth: f64,
    cos_azimuth: f64,
    sin_elevation: f64,
    cos_elevation: f64,
}

impl Projection {
    fn new(options: &ArenaOptions) -> Self {
        let (sin_azimuth, cos_azimuth) = options.view_azimuth_degrees.to_radians().sin_cos();
        let (sin_elevation, cos_elevation) = options.view_elevation_degrees.to_radians().sin_cos();
        Self {
            sin_azimuth,
            cos_azimuth,
            sin_elevation,
            cos_elevation,
        }
    }

    fn project(&self, [x, y, z]: [f64; 3]) -> Point {
        let (a, b) = (self.sin_azimuth, self.cos_azimuth);
        let (s, c) = (self.sin_elevation, self.cos_elevation);
        [b * x + a * y, s * (a * x - b * y) - c * z]
    }
}

struct View {
    projection: Projection,
    scale: f64,
    origin: Point,
}

impl View {
    fn pixel(&self, [x, y]: Point) -> Point {
        [
            self.origin[0] + self.scale * x,
            self.origin[1] + self.scale * y,
        ]
    }
}

pub(crate) struct Arena {
    view: View,
    edges: String,
    history: BTreeMap<u32, VecDeque<(i64, Point)>>,
    trail_frames: usize,
    rig: Option<CameraRig>,
}

impl Arena {
    pub fn load(
        options: &ArenaOptions,
        width: usize,
        height: usize,
        rig: Option<&CameraRig>,
    ) -> Result<Self> {
        let path = &options.stl;
        let mut file = File::open(path).wrap_err_with(|| format!("Opening arena {path}"))?;
        let mesh = stl_io::read_stl(&mut file).wrap_err_with(|| format!("Reading arena {path}"))?;
        let projection = Projection::new(options);
        let vertices: Vec<_> = mesh
            .vertices
            .iter()
            .map(|v| {
                projection.project(std::array::from_fn(|i| {
                    f64::from(v[i]) * options.scale.unwrap_or(1.) + options.offset[i]
                }))
            })
            .collect();
        let rig = rig.filter(|_| options.show_cameras || options.show_rays_to_3d_object);
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        let camera_bounds = rig
            .into_iter()
            .flat_map(|rig| rig.bounds(&projection, options.camera_frustum_depth));
        for p in vertices.iter().copied().chain(camera_bounds) {
            for i in 0..2 {
                ensure!(p[i].is_finite(), "Invalid vertex in {path}");
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        let (w, h) = (width as f64, height as f64);
        let scale = 0.9 * (w / (max[0] - min[0])).min(h / (max[1] - min[1]));
        ensure!(
            scale.is_finite() && scale > 0.,
            "Empty or degenerate arena {path}"
        );
        let view = View {
            projection,
            scale,
            origin: [
                (w - (min[0] + max[0]) * scale) / 2.,
                (h - (min[1] + max[1]) * scale) / 2.,
            ],
        };
        // Draw each mesh edge once. Omit subpixel edges and coplanar diagonals.
        let mut normals = BTreeMap::new();
        for face in mesh.faces {
            let [a, b, c] = face.vertices;
            for (i, j) in [(a, b), (b, c), (c, a)] {
                normals
                    .entry((i.min(j), i.max(j)))
                    .and_modify(|(normal, hidden)| {
                        *hidden =
                            *normal == face.normal && face.normal != stl_io::Normal::new([0.; 3])
                    })
                    .or_insert((face.normal, false));
            }
        }
        let mut edges = String::new();
        for ((i, j), (_, hidden)) in normals {
            if hidden {
                continue;
            }
            let [x, y] = view.pixel(vertices[i]);
            let [u, v] = view.pixel(vertices[j]);
            if (x - u).hypot(y - v) >= 1. {
                write!(edges, "M{x:.1},{y:.1}L{u:.1},{v:.1}")?;
            }
        }
        Ok(Self {
            view,
            edges,
            history: BTreeMap::new(),
            trail_frames: options.trail_frames,
            rig: rig.cloned(),
        })
    }

    pub fn render(
        &mut self,
        frame: &BraidzFrameInfo,
        opts: &VideoOutputOptions,
        width: usize,
        height: usize,
    ) -> String {
        let mut svg = format!(
            r##"<rect width="{width}" height="{height}" fill="#142d50"/><path d="{}" fill="none" stroke="#7999ba" stroke-width="1"/>"##,
            self.edges
        );
        let panel = opts.arena.as_ref().expect("arena configured");
        if let Some(rig) = &self.rig
            && panel.show_cameras
        {
            rig.draw_cameras(&mut svg, &self.view, panel.camera_frustum_depth);
        }
        if let Some(legend) = &panel.legend {
            draw_legend(&mut svg, legend, width, height).unwrap();
        }
        let now = frame.frame_num;
        // Never join tracks across gaps, even if an ID returns later.
        self.history.retain(|_, track| {
            track
                .back()
                .is_some_and(|(t, _)| t.checked_add(1) == Some(now))
        });
        for row in &frame.kalman_estimates {
            let id = row.obj_id;
            let Some(color) = opts.color(id) else {
                continue;
            };
            let color = if color.is_empty() { "#4be5ed" } else { color };
            let p = self
                .view
                .pixel(self.view.projection.project([row.x, row.y, row.z]));
            if !p.iter().all(|v| v.is_finite()) {
                continue;
            }
            if let Some(rig) = &self.rig
                && panel.show_rays_to_3d_object
            {
                rig.draw_rays_to_3d_object(&mut svg, &self.view, row, p, color);
            }
            let track = self.history.entry(id).or_default();
            track.push_back((now, p));
            if track.len() > self.trail_frames.saturating_add(1) {
                track.pop_front();
            }
            if track.len() > 1 {
                write!(
                    svg,
                    r#"<polyline stroke="{color}" stroke-width="5" fill="none" points=""#
                )
                .unwrap();
                for (_, [x, y]) in track.iter() {
                    write!(svg, "{x:.2},{y:.2} ").unwrap();
                }
                svg.push_str("\"/>");
            }
            let [x, y] = p;
            write!(svg,r#"<circle cx="{x}" cy="{y}" r="12" fill="{color}"/><text x="{}" y="{}" font-family="DejaVu Sans, Arial, sans-serif" font-size="36" fill="{color}">{id}</text>"#,x+10.,y-10.).unwrap();
        }
        let bar = self.view.scale * panel.scale_bar_length;
        let label = scale_bar_label(panel.scale_bar_length);
        write!(svg,r#"<path d="M20,24h{bar}" stroke="white" stroke-width="3"/><text x="20" y="62" font-size="32" font-family="DejaVu Sans, Arial, sans-serif" fill="white">{label}</text>"#).unwrap();
        svg
    }
}

/// Draw a line of text, escaped for SVG, near the bottom of the arena panel.
fn draw_legend(svg: &mut String, text: &str, width: usize, height: usize) -> std::fmt::Result {
    tagger::new(svg)
        .elem("text", |d| {
            d.attr("x", width / 2)?;
            d.attr("y", height - std::cmp::min(height / 8, 200))?;
            d.attr("text-anchor", "middle")?;
            d.attr("font-size", 40)?;
            d.attr("font-family", "DejaVu Sans, Arial, sans-serif")?;
            d.attr("fill", "white")
        })?
        .build(|w| w.put_raw(text))
}

/// A length in metres as centimetres below one metre, e.g. "10 cm" or "2.5 m".
fn scale_bar_label(metres: f64) -> String {
    // Round to micrometres so that 0.1 m is not shown as 10.000000000000002 cm.
    let round = |v: f64| (v * 1e6).round() / 1e6;
    if metres < 1. {
        format!("{} cm", round(metres * 100.))
    } else {
        format!("{} m", round(metres))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Validate, VideoOutputConfig};

    #[test]
    fn stl_with_relative_path_and_filtered_trails() -> Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(
            dir.path().join("arena.stl"),
            "solid arena\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1000 0 0\nvertex 0 500 0\nendloop\nendfacet\nendsolid arena\n",
        )?;
        let config: VideoOutputConfig = toml::from_str(
            r##"
filename = "demo.mp4"
[video_options]
object_ids = [8, 1]
object_colors = ["#123abc", "#fed123"]
[video_options.arena]
stl = "arena.stl"
scale = 0.001
trail_frames = 1
"##,
        )?;
        let config = config.validate(Some(dir.path()))?;
        let opts = &config.valid().video_options;
        assert_eq!(opts.color(8), Some("#123abc"));
        assert_eq!(opts.color(1), Some("#fed123"));
        assert_eq!(opts.color(2), None);
        let mut arena = Arena::load(opts.arena.as_ref().unwrap(), 640, 360, None)?;
        assert!(!arena.edges.is_empty());
        assert!(arena.view.scale > 500.);
        let csv = "obj_id,frame,timestamp,x,y,z,xvel,yvel,zvel,P00,P01,P02,P11,P12,P22,P33,P44,P55\n8,1,1.0,0.2,0.1,0,0,0,0,0,0,0,0,0,0,0,0,0\n";
        let mut frame = BraidzFrameInfo {
            frame_num: 1,
            trigger_timestamp: None,
            kalman_estimates: csv::Reader::from_reader(csv.as_bytes())
                .deserialize()
                .collect::<Result<_, _>>()?,
        };
        let first = arena.render(&frame, opts, 640, 360);
        assert!(first.contains("#123abc"));
        assert!(!first.contains("polyline"));
        for n in [2, 3] {
            frame.frame_num = n;
            assert!(arena.render(&frame, opts, 640, 360).contains("polyline"));
        }
        assert_eq!(arena.history[&8].len(), 2);
        frame.frame_num = 5;
        assert!(!arena.render(&frame, opts, 640, 360).contains("polyline"));
        Ok(())
    }

    #[test]
    fn view_direction_and_scale_bar() -> Result<()> {
        let options = |extra: &str| -> Result<ArenaOptions> {
            Ok(toml::from_str(&format!("stl = \"arena.stl\"\n{extra}"))?)
        };
        // The default view, written in radians.
        let default = Projection::new(&options("")?);
        let (a, b) = (std::f64::consts::PI + 0.32).sin_cos();
        let (s, c) = 0.42_f64.sin_cos();
        let near = |p: Point, q: Point| (p[0] - q[0]).abs() < 1e-12 && (p[1] - q[1]).abs() < 1e-12;
        assert!(near(
            default.project([1., 2., 3.]),
            [b + a * 2., s * (a - b * 2.) - c * 3.]
        ));
        // From the side, looking along +Y: +X is right and +Z is up.
        let side = Projection::new(&options(
            "view_azimuth_degrees = 0\nview_elevation_degrees = 0",
        )?);
        assert!(near(side.project([1., 2., 3.]), [1., -3.]));
        // From above, turned a quarter turn: +Y is right and +X is down.
        let top = Projection::new(&options(
            "view_azimuth_degrees = 90\nview_elevation_degrees = 90",
        )?);
        assert!(near(top.project([1., 2., 3.]), [2., 1.]));

        assert_eq!(scale_bar_label(0.1), "10 cm");
        assert_eq!(scale_bar_label(0.025), "2.5 cm");
        assert_eq!(scale_bar_label(2.5), "2.5 m");
        Ok(())
    }

    #[test]
    fn legend_escapes_svg_content() -> Result<()> {
        let mut svg = String::new();
        draw_legend(&mut svg, "a < b & c", 640, 360)?;
        assert!(svg.contains("a &lt; b &amp; c</text>"), "{svg}");
        Ok(())
    }
}
