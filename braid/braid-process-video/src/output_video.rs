// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use eyre::Result;
use std::io::Write;

use strand_cam_remote_control::{Mp4Codec, Mp4RecordingConfig};
use strand_dynamic_frame::DynamicFrameOwned;

use crate::{PerCamRenderFrame, arena::Arena, config::VideoOutputOptions};

fn display_frame<'a, 'cam>(
    options: &VideoOutputOptions,
    current: &'a PerCamRenderFrame<'cam>,
    previous: Option<&'a PerCamRenderFrame<'cam>>,
) -> &'a PerCamRenderFrame<'cam> {
    if options.hold_last_frame && current.png_buf.is_none() {
        previous.unwrap_or(current)
    } else {
        current
    }
}

fn dilated_timestamp(
    first: &jiff::ZonedDateTime,
    current: &jiff::ZonedDateTime,
    factor: f32,
) -> jiff::ZonedDateTime {
    let micros = current.duration_since(first).as_micros();
    first + jiff::SignedDuration::from_micros((micros as f64 * f64::from(factor)).round() as i64)
}

/// The SVG transform from the pixels of a camera to the composite, in which
/// the cropped image has its top left corner at `position`.
fn panel_transform(
    position: (usize, usize),
    [left, top, width, height]: [u32; 4],
    rotate_180: bool,
) -> String {
    let (x, y) = position;
    if rotate_180 {
        let (right, bottom) = (left + width, top + height);
        format!("translate({x},{y}) translate({right},{bottom}) scale(-1)")
    } else {
        format!("translate({x},{y}) translate(-{left},-{top})")
    }
}

fn draw_caption(
    w: &mut tagger::ElemWriter<impl std::fmt::Write>,
    text: &str,
    svg_width: usize,
    svg_height: usize,
) -> std::fmt::Result {
    let size = (svg_width as f64 / 60.).min(svg_height as f64 / 14.);
    let height = svg_height as f64;
    w.single("rect", |d| {
        d.attr("x", 0)?;
        d.attr("y", height - 2. * size)?;
        d.attr("width", svg_width)?;
        d.attr("height", 2. * size)?;
        d.attr("fill", "#07192d")?;
        d.attr("fill-opacity", 0.9)
    })?;
    w.elem("text", |d| {
        d.attr("x", svg_width / 2)?;
        d.attr("y", height - 0.65 * size)?;
        d.attr("text-anchor", "middle")?;
        d.attr("font-family", "DejaVu Sans, Arial, sans-serif")?;
        d.attr("font-size", size)?;
        d.attr("fill", "white")
    })?
    .build(|w| w.put_raw(text))
}

pub(crate) struct VideoStorage<'lib> {
    pub(crate) path: std::path::PathBuf,
    pub(crate) mp4_writer: mp4_writer::Mp4Writer<'lib, std::fs::File>,
    /// Moves the finished movie to `path`. Until [`Self::close`] it is written
    /// beside it, so a failed run leaves no truncated movie there.
    pending: pending_file::PendingFile,
    /// timestamp of first frame
    pub(crate) first_timestamp: Option<jiff::ZonedDateTime>,
    pub(crate) feature_radius: String,
    pub(crate) reprojected_radius: String,
    pub(crate) feature_style: String,
    pub(crate) reprojected_style: String,
    pub(crate) cam_text_style: String,
    pub(crate) video_options: VideoOutputOptions,
    positions: Vec<(usize, usize)>,
    arena: Option<Arena>,
    camera_width: usize,
    height: usize,
    width: usize,
    fonts: usvg::FontdbResolver,
}

impl<'lib> VideoStorage<'lib> {
    pub(crate) fn new(
        v: &crate::config::VideoOutputConfig,
        output_filename: &std::path::Path,
        sources: &[crate::CameraSource],
        rig: Option<&crate::arena::CameraRig>,
    ) -> Result<Self> {
        if output_filename
            .extension()
            .and_then(|x| x.to_str())
            .map(|x| x.to_ascii_lowercase())
            != Some("mp4".to_string())
        {
            eyre::bail!("expected extension mp4");
        }
        let (fd, pending) = pending_file::PendingFile::create(output_filename)?;

        let mp4_cfg = match v.video_options.codec {
            crate::config::VideoCodecConfig::OpenH264 => {
                use strand_cam_remote_control::OpenH264Preset;
                let preset = OpenH264Preset::AllFrames;
                let codec = Mp4Codec::H264OpenH264(strand_cam_remote_control::OpenH264Options {
                    debug: false,
                    error_if_cropped: false,
                    preset,
                });
                Mp4RecordingConfig {
                    codec,
                    max_framerate: Default::default(),
                    h264_metadata: None,
                }
            }
            crate::config::VideoCodecConfig::LessAvc => Mp4RecordingConfig {
                codec: Mp4Codec::H264LessAvc,
                max_framerate: Default::default(),
                h264_metadata: None,
            },
        };

        let mp4_writer = mp4_writer::Mp4Writer::new(fd, mp4_cfg, None)?;
        let composite_margin_pixels = v
            .video_options
            .composite_margin_pixels
            .unwrap_or(crate::DEFAULT_COMPOSITE_MARGIN_PIXELS);

        let options = &v.video_options;
        let columns = options.columns.unwrap_or(sources.len());
        let margin = composite_margin_pixels;
        let mut positions = Vec::new();
        let mut camera_width = 0;
        let mut height = 0;
        for row in sources.chunks(columns) {
            let mut x = 0;
            let mut row_height = 0;
            for source in row {
                let cam = &source.per_cam_render;
                let (w, h) = if let Some([left, top, w, h]) = options.crop {
                    let (w, h) = (w as usize, h as usize);
                    eyre::ensure!(
                        w > 0
                            && h > 0
                            && left as usize + w <= cam.width
                            && top as usize + h <= cam.height,
                        "Crop outside image for {}",
                        cam.best_name
                    );
                    (w, h)
                } else {
                    (cam.width, cam.height)
                };
                positions.push((x + margin, height + margin));
                x += w + 2 * margin;
                row_height = row_height.max(h + 2 * margin);
            }
            camera_width = camera_width.max(x);
            height += row_height;
        }
        let arena = options
            .arena
            .as_ref()
            .map(|options| Arena::load(options, camera_width, height, rig))
            .transpose()?;
        let width = if arena.is_some() {
            camera_width * 2
        } else {
            camera_width
        };
        let feature_radius = v
            .video_options
            .feature_radius
            .clone()
            .unwrap_or_else(|| crate::DEFAULT_FEATURE_RADIUS.to_string());
        let feature_style = v
            .video_options
            .feature_style
            .clone()
            .unwrap_or_else(|| crate::DEFAULT_FEATURE_STYLE.to_string());

        let reprojected_radius = v
            .video_options
            .reprojected_radius
            .clone()
            .unwrap_or_else(|| crate::DEFAULT_REPROJECTED_RADIUS.to_string());
        let reprojected_style = v
            .video_options
            .reprojected_style
            .clone()
            .unwrap_or_else(|| crate::DEFAULT_REPROJECTED_STYLE.to_string());

        let cam_text_style = v
            .video_options
            .cam_text_style
            .clone()
            .unwrap_or_else(|| crate::DEFAULT_CAMERA_TEXT_STYLE.to_string());

        Ok(Self {
            path: output_filename.to_path_buf(),
            mp4_writer,
            pending,
            first_timestamp: None,
            feature_radius,
            reprojected_radius,
            feature_style,
            reprojected_style,
            cam_text_style,
            video_options: (*v.video_options).clone(),
            positions,
            arena,
            camera_width,
            width,
            height,
            fonts: usvg::FontdbResolver::system(),
        })
    }

    pub(crate) async fn render_frame(
        &mut self,
        out_fno: usize,
        synced_data: &crate::SyncedPictures,
        all_cam_render_data: &[PerCamRenderFrame<'_>],
        previous: &[Option<PerCamRenderFrame<'_>>],
    ) -> Result<()> {
        let options = &self.video_options;
        let positions = &self.positions;
        let arena_svg = if let Some(arena) = &mut self.arena {
            let frame = synced_data
                .braidz_info
                .as_ref()
                .ok_or_else(|| eyre::eyre!("Arena view needs input_braidz"))?;
            Some(arena.render(frame, options, self.camera_width, self.height))
        } else {
            None
        };
        let feature_radius = &self.feature_radius;
        let reprojected_radius = &self.reprojected_radius;
        let feature_style = &self.feature_style;
        let reprojected_style = &self.reprojected_style;
        let cam_text_style = &self.cam_text_style;

        let ts = &synced_data.timestamp;

        let save_ts = if let Some(factor) = options.time_dilation_factor {
            let first = self.first_timestamp.get_or_insert_with(|| ts.clone());
            dilated_timestamp(first, ts, factor)
        } else {
            ts.clone()
        };

        // Draw SVG
        let mut wtr = tagger::new(tagger::upgrade_write(Vec::<u8>::new()));
        let svg_width = self.width;
        let svg_height = self.height;
        wtr.elem("svg", |d| {
            d.attr("xmlns", "http://www.w3.org/2000/svg")?;
            d.attr("xmlns:xlink", "http://www.w3.org/1999/xlink")?;
            if let Some(width) = options.output_width {
                let height = (width as f64 * svg_height as f64 / svg_width as f64 / 2.)
                    .round()
                    .max(1.) as usize
                    * 2;
                d.attr("width", width)?;
                d.attr("height", height)?;
            }
            d.attr("viewBox", format_args!("0 0 {} {}", svg_width, svg_height))
        })?
        .build(|w| {
            // Write a filled white rectangle for background.
            w.single("rect", |d| {
                d.attr("x", 0)?;
                d.attr("y", 0)?;
                d.attr("width", svg_width)?;
                d.attr("height", svg_height)?;
                d.attr("style", "fill:white")
            })?;

            // Create an SVG group.
            w.elem("g", |_| Ok(()))?.build(|w| {
                for (cam_idx, cam_render_data) in all_cam_render_data.iter().enumerate() {
                    let (curx, cury) = positions[cam_idx];
                    let cam_render_data = display_frame(
                        options,
                        cam_render_data,
                        previous.get(cam_idx).and_then(Option::as_ref),
                    );
                    let [left, top, width, height] = options.crop.unwrap_or([
                        0,
                        0,
                        cam_render_data.p.width as u32,
                        cam_render_data.p.height as u32,
                    ]);

                    // Create a clipPath for the camera image size.
                    w.elem("clipPath", |d| {
                        d.attr("id", format!("clip-path-{}", cam_idx))
                    })?
                    .build(|w| {
                        w.single("rect", |d| {
                            d.attr("x", left)?;
                            d.attr("y", top)?;
                            d.attr("width", width)?;
                            d.attr("height", height)?;
                            Ok(())
                        })?;
                        Ok(())
                    })?;

                    // Create a group using the clipPath above
                    w.elem("g", |d| {
                        d.attr(
                            "transform",
                            panel_transform(
                                (curx, cury),
                                [left, top, width, height],
                                cam_render_data.p.rotate_180,
                            ),
                        )?;
                        d.attr("clip-path", format!("url(#clip-path-{})", cam_idx))
                    })?
                    .build(|w| {
                        // Draw image from camera
                        if let Some(png_buf) = &cam_render_data.png_buf {
                            use base64::Engine;
                            let png_base64_buf =
                                base64::engine::general_purpose::STANDARD.encode(png_buf);
                            let data_url = format!("data:image/png;base64,{}", png_base64_buf);
                            w.single("image", |d| {
                                d.attr("x", 0)?;
                                d.attr("y", 0)?;
                                d.attr("width", cam_render_data.p.width)?;
                                d.attr("height", cam_render_data.p.height)?;
                                d.attr("xlink:href", data_url)
                            })?;
                        }

                        // Draw camera points
                        for xy in cam_render_data.points.iter() {
                            w.single("circle", |d| {
                                d.attr("cx", xy.0.as_ref())?;
                                d.attr("cy", xy.1.as_ref())?;
                                d.attr("r", feature_radius)?;
                                d.attr("style", feature_style)
                            })?;
                        }

                        // Draw 3d points
                        for point in &cam_render_data.reprojected_points {
                            let Some(color) = options.color(point.id) else {
                                continue;
                            };
                            let xy = point.xy;
                            w.single("circle", |d| {
                                d.attr("cx", xy.0.as_ref())?;
                                d.attr("cy", xy.1.as_ref())?;
                                d.attr("r", reprojected_radius)?;
                                if color.is_empty() {
                                    d.attr("style", reprojected_style)
                                } else {
                                    d.attr("style", format!("{reprojected_style};stroke:{color}"))
                                }
                            })?;
                        }

                        Ok(())
                    })?;

                    // Create a group as above but without clipping
                    w.elem("g", |d| {
                        d.attr("transform", format!("translate({curx},{cury})"))?;
                        Ok(())
                    })?
                    .build(|w| {
                        if options.arena.as_ref().is_some_and(|a| a.show_cameras) {
                            w.single("rect", |d| {
                                d.attr("x", 20)?;
                                d.attr("y", 20)?;
                                d.attr("width", 88)?;
                                d.attr("height", 72)?;
                                d.attr("rx", 10)?;
                                d.attr("fill", "#ffcf66")
                            })?;
                            w.elem("text", |d| {
                                d.attr("x", 64)?;
                                d.attr("y", 77)?;
                                d.attr("text-anchor", "middle")?;
                                d.attr("font-family", "DejaVu Sans, Arial, sans-serif")?;
                                d.attr("font-size", 58)?;
                                d.attr("font-weight", "bold")?;
                                d.attr("fill", "#142d50")
                            })?
                            .build(|w| w.put_raw(cam_idx + 1))?;
                        }
                        // Draw text annotation with camera names
                        {
                            let cam_text = format!(
                                "{} {}",
                                cam_render_data.p.best_name,
                                strand_datetime_conversion::display_compat(&cam_render_data.pts_dt)
                            );
                            w.elem("text", |d| {
                                d.attr(
                                    "x",
                                    if options.arena.as_ref().is_some_and(|a| a.show_cameras) {
                                        124
                                    } else {
                                        10
                                    },
                                )?;
                                d.attr("y", format!("{}", 10))?;
                                d.attr("dy", "1em")?;
                                d.attr("style", cam_text_style)?;
                                Ok(())
                            })?
                            .build(|w| w.put_raw(cam_text))?;
                        }

                        Ok(())
                    })?;
                }
                if let Some(svg) = arena_svg {
                    w.elem("svg", |d| {
                        d.attr("x", self.camera_width)?;
                        d.attr("width", self.camera_width)?;
                        d.attr("height", self.height)
                    })?
                    .build(|w| w.put_raw_escapable(svg))?;
                }
                if let Some(text) = &options.caption {
                    draw_caption(w, text, svg_width, svg_height)?;
                }
                Ok(())
            })?;
            Ok(())
        })?;
        // Get the SVG file contents.
        let fmt_wtr = wtr.into_writer();
        let svg_buf = {
            fmt_wtr.error?;
            fmt_wtr.inner
        };

        // Now parse the SVG file.
        let rtree = usvg::Tree::from_data(
            &svg_buf,
            &usvg::Options::default(),
            &usvg::Resolvers {
                font: &self.fonts,
                ..Default::default()
            },
        )?;

        // Now render the SVG file to a pixmap.
        let pixmap_size = rtree.size().to_int_size();
        let mut pixmap =
            resvg::tiny_skia::Pixmap::new(pixmap_size.width(), pixmap_size.height()).unwrap();
        // A rounded output height can leave partial pixels at the viewBox edges.
        pixmap.fill(resvg::tiny_skia::Color::WHITE);
        resvg::render(
            &rtree,
            resvg::tiny_skia::Transform::default(),
            &mut pixmap.as_mut(),
        );

        if self.video_options.save_debug_images {
            // Write composited SVG to disk.
            let mut debug_svg_fd = std::fs::File::create(format!("frame{:05}.svg", out_fno))?;
            debug_svg_fd.write_all(&svg_buf)?;

            // Write rasterized image to disk as PNG.
            let fname = format!("frame{:05}.png", out_fno);
            pixmap.save_png(&fname)?;
        }

        // Save the pixmap into the MP4 file being saved.
        let rasterized = crate::tiny_skia_frame::Frame::new(pixmap)?;
        let dyframe = DynamicFrameOwned::from_static_ref(&rasterized);
        self.mp4_writer.write_dynamic(&dyframe.borrow(), save_ts)?;

        Ok(())
    }

    pub(crate) async fn close(self) -> Result<()> {
        let Self {
            mut mp4_writer,
            pending,
            ..
        } = self;
        mp4_writer.finish()?;
        drop(mp4_writer);
        pending.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PerCamRender;
    use braid_types::RawCamName;

    #[test]
    fn caption_escapes_svg_content() -> eyre::Result<()> {
        let mut writer = tagger::new(String::new());
        draw_caption(&mut writer, "20 fps & <40 Hz>", 1600, 502)?;
        let svg = writer.into_writer();
        assert!(svg.contains("20 fps &amp; &lt;40 Hz&gt;"));
        assert!(svg.contains("text-anchor=\"middle\""));
        Ok(())
    }

    #[test]
    fn turning_keeps_the_crop_in_its_panel() {
        // A white image with a black pixel at the top left of the crop.
        let render = |rotate_180| {
            let transform = panel_transform((3, 2), [10, 20, 5, 4], rotate_180);
            let svg = format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='12' height='9'>\
                 <g transform='{transform}'><rect x='10' y='20' width='1' height='1'/></g></svg>"
            );
            let tree =
                usvg::Tree::from_str(&svg, &usvg::Options::default(), &usvg::Resolvers::default())
                    .unwrap();
            let mut pixmap = resvg::tiny_skia::Pixmap::new(12, 9).unwrap();
            resvg::render(&tree, Default::default(), &mut pixmap.as_mut());
            let black = pixmap.pixels().iter().position(|p| p.alpha() == 255);
            black.map(|i| (i % 12, i / 12))
        };
        assert_eq!(render(false), Some((3, 2)));
        assert_eq!(render(true), Some((3 + 4, 2 + 3)));
    }

    #[test]
    fn holding_is_per_output_and_keeps_the_whole_frame() {
        let camera = PerCamRender {
            best_name: "a".into(),
            raw_name: RawCamName::new("a".into()),
            frame0_png_buf: vec![].into(),
            width: 10,
            height: 10,
            rotate_180: false,
        };
        let mut last = camera.new_render_data(jiff::ZonedDateTime::now());
        last.png_buf = Some(vec![1]);
        let mut current = camera.new_render_data(jiff::ZonedDateTime::now());
        let mut opts = VideoOutputOptions::default();
        assert!(std::ptr::eq(
            display_frame(&opts, &current, Some(&last)),
            &current
        ));
        opts.hold_last_frame = true;
        assert!(std::ptr::eq(display_frame(&opts, &current, None), &current));
        assert!(std::ptr::eq(
            display_frame(&opts, &current, Some(&last)),
            &last
        ));
        current.png_buf = Some(vec![2]);
        assert!(std::ptr::eq(
            display_frame(&opts, &current, Some(&last)),
            &current
        ));
    }

    #[test]
    fn slow_motion_is_relative_to_first_frame() {
        let first = jiff::ZonedDateTime::now();
        let second = &first + jiff::SignedDuration::from_millis(25);
        assert_eq!(
            dilated_timestamp(&first, &second, 2.)
                .duration_since(&first)
                .as_millis(),
            50
        );
    }
}
