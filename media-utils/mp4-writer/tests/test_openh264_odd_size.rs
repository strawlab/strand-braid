// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Frames with an odd width or height, saved with OpenH264.
//!
//! OpenH264 writes 4:2:0 chroma, with which H.264 cannot store an odd width
//! or height. It drops the last column or row. Monochrome cameras with an odd
//! width are common (e.g. 659x494), so this is the default; with
//! `OpenH264Options::error_if_cropped`, writing such a frame is an error.

#![cfg(feature = "openh264")]

use std::path::Path;

use eyre::Result;
use machine_vision_formats::PixFmt;
use strand_cam_remote_control::{Mp4Codec, Mp4RecordingConfig, OpenH264Options, OpenH264Preset};
use strand_dynamic_frame::DynamicFrameOwned;

/// Maximum difference of a decoded luma sample from the input.
const MAX_DIFF: u8 = 25;

/// The luma value at column `x`, row `y`: smooth, and changing in both
/// directions.
fn luma(x: usize, y: usize) -> u8 {
    (((x + 2 * y) / 8) % 256) as u8
}

/// A frame in which every pixel is gray, with the brightness of [`luma`].
fn frame(width: u32, height: u32, pixfmt: PixFmt) -> DynamicFrameOwned {
    let bytes_per_pixel = pixfmt.bits_per_pixel() as usize / 8;
    let stride = width as usize * bytes_per_pixel;
    let mut buf = Vec::with_capacity(stride * height as usize);
    for y in 0..height as usize {
        for x in 0..width as usize {
            buf.extend(std::iter::repeat_n(luma(x, y), bytes_per_pixel));
        }
    }
    DynamicFrameOwned::from_buf(width, height, stride, buf, pixfmt).unwrap()
}

fn write_mp4(
    path: &Path,
    frame: &DynamicFrameOwned,
    error_if_cropped: bool,
) -> std::result::Result<(), mp4_writer::Error> {
    let cfg = Mp4RecordingConfig {
        codec: Mp4Codec::H264OpenH264(OpenH264Options {
            debug: false,
            preset: OpenH264Preset::AllFrames,
            error_if_cropped,
        }),
        max_framerate: Default::default(),
        h264_metadata: None,
    };
    let fd = std::fs::File::create(path).unwrap();
    #[cfg(feature = "nv-encode")]
    let mut writer = mp4_writer::Mp4Writer::new(fd, cfg, None)?;
    #[cfg(not(feature = "nv-encode"))]
    let mut writer = mp4_writer::Mp4Writer::new(fd, cfg)?;
    writer.write_dynamic(&frame.borrow(), jiff::Timestamp::new(61, 0).unwrap())?;
    writer.finish()?;
    Ok(())
}

/// Width and height of the video stream, as ffprobe reports them.
fn ffprobe_size(path: &Path) -> Result<(usize, usize)> {
    let output = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=width,height", "-of", "csv=p=0"])
        .arg(path)
        .output()?;
    eyre::ensure!(output.status.success(), "ffprobe failed");
    let text = String::from_utf8(output.stdout)?;
    let (width, height) = text.trim().split_once(',').unwrap();
    Ok((width.parse()?, height.parse()?))
}

/// The luma plane of the first frame, decoded by ffmpeg.
fn ffmpeg_luma(path: &Path) -> Result<Vec<u8>> {
    let output = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-pix_fmt", "gray", "-f", "rawvideo", "-"])
        .output()?;
    eyre::ensure!(output.status.success(), "ffmpeg failed");
    Ok(output.stdout)
}

/// By default, a frame is saved with its width and height rounded down to
/// even numbers, and the picture that remains is the input.
#[test]
fn odd_sizes_are_cropped_to_even() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for (pixfmt, width, height) in [
        // A common monochrome camera.
        (PixFmt::Mono8, 659, 494),
        (PixFmt::Mono8, 658, 493),
        (PixFmt::Mono8, 659, 493),
        (PixFmt::RGB8, 659, 494),
        (PixFmt::RGB8, 659, 493),
        // Even sizes are saved as they are.
        (PixFmt::Mono8, 658, 494),
    ] {
        let what = format!("{pixfmt:?} {width}x{height}");
        let path = dir.path().join(format!("{pixfmt:?}-{width}x{height}.mp4"));
        write_mp4(&path, &frame(width, height, pixfmt), false)?;

        let saved_width = width as usize / 2 * 2;
        let saved_height = height as usize / 2 * 2;
        assert_eq!(ffprobe_size(&path)?, (saved_width, saved_height), "{what}");

        let decoded = ffmpeg_luma(&path)?;
        assert_eq!(decoded.len(), saved_width * saved_height, "{what}");
        for (y, row) in decoded.chunks_exact(saved_width).enumerate() {
            for (x, value) in row.iter().enumerate() {
                assert!(
                    value.abs_diff(luma(x, y)) <= MAX_DIFF,
                    "{what}: at ({x},{y}) decoded {value}, input {}",
                    luma(x, y)
                );
            }
        }
    }
    Ok(())
}

/// With `error_if_cropped`, a frame with an odd width or height is refused,
/// and one with an even size is saved.
#[test]
fn error_if_cropped_refuses_odd_sizes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("movie.mp4");
    for (pixfmt, width, height) in [
        (PixFmt::Mono8, 659, 494),
        (PixFmt::Mono8, 658, 493),
        (PixFmt::RGB8, 659, 494),
    ] {
        match write_mp4(&path, &frame(width, height, pixfmt), true) {
            Err(mp4_writer::Error::OpenH264WouldCrop {
                width: w,
                height: h,
            }) => assert_eq!((w, h), (width, height)),
            other => panic!("{pixfmt:?} {width}x{height}: {other:?}"),
        }
    }

    write_mp4(&path, &frame(658, 494, PixFmt::Mono8), true)?;
    assert_eq!(ffprobe_size(&path)?, (658, 494));
    Ok(())
}
