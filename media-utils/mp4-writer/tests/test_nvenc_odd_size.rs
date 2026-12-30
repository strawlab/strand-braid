// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Frames with an odd width or height, saved with NVENC.
//!
//! The encoder is given NV12, in which one chroma sample covers two columns
//! and two rows. The last column or row of a frame with an odd width or
//! height is dropped, as with OpenH264. With
//! `NvidiaH264Options::error_if_cropped`, writing such a frame is an error.
//!
//! Only [`odd_sizes_are_cropped_to_even`] uses the encoder. It is ignored
//! unless asked for, as it needs an NVIDIA GPU:
//!
//! ```sh
//! cargo test -p mp4-writer --features nv-encode --test test_nvenc_odd_size -- --include-ignored
//! ```
//!
//! The other tests need neither the NVIDIA libraries nor a GPU. They check
//! that the size is dealt with before the encoder is set up, and that a
//! cropped frame fits the input buffer of the encoder.

#![cfg(feature = "nv-encode")]

use std::path::Path;

use eyre::Result;
use machine_vision_formats::{PixFmt, image_ref::ImageRefMut, pixel_format};

use strand_cam_remote_control::{Mp4Codec, Mp4RecordingConfig, NvidiaH264Options};
use strand_dynamic_frame::DynamicFrameOwned;

/// Maximum difference of a decoded luma sample from the input.
const MAX_LUMA_DIFF: u8 = 25;

/// Maximum difference of a decoded chroma sample from neutral (128).
const MAX_CHROMA_DIFF: u8 = 8;

/// The luma value at column `x`, row `y`: smooth, and changing in both
/// directions.
fn luma(x: usize, y: usize) -> u8 {
    (32 + (x + y) / 8) as u8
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

fn config(error_if_cropped: bool) -> Mp4RecordingConfig {
    Mp4RecordingConfig {
        codec: Mp4Codec::H264NvEnc(NvidiaH264Options {
            error_if_cropped,
            ..Default::default()
        }),
        max_framerate: Default::default(),
        h264_metadata: None,
    }
}

/// Write one frame with NVENC, with the NVIDIA libraries not loaded.
fn write_frame_without_libs(
    width: u32,
    height: u32,
    pixfmt: PixFmt,
    error_if_cropped: bool,
) -> std::result::Result<(), mp4_writer::Error> {
    let fd = std::io::Cursor::new(Vec::new());
    let mut writer = mp4_writer::Mp4Writer::new(fd, config(error_if_cropped), None)?;
    let frame = frame(width, height, pixfmt);
    writer.write_dynamic(&frame.borrow(), jiff::Timestamp::new(61, 0).unwrap())
}

/// With `error_if_cropped`, a frame with an odd width or height is refused.
#[test]
fn error_if_cropped_refuses_odd_sizes() {
    for (pixfmt, width, height) in [
        // A common monochrome camera.
        (PixFmt::Mono8, 659, 494),
        (PixFmt::Mono8, 658, 493),
        (PixFmt::RGB8, 659, 493),
    ] {
        match write_frame_without_libs(width, height, pixfmt, true) {
            Err(mp4_writer::Error::NvencWouldCrop {
                width: w,
                height: h,
            }) => assert_eq!((w, h), (width, height)),
            other => panic!("{pixfmt:?} {width}x{height}: {other:?}"),
        }
    }
}

/// A frame which is not refused gets as far as needing the NVIDIA libraries.
#[test]
fn other_frames_are_not_refused() {
    for (width, height, error_if_cropped) in [(659, 493, false), (658, 494, true)] {
        match write_frame_without_libs(width, height, PixFmt::Mono8, error_if_cropped) {
            Err(mp4_writer::Error::NvencLibsNotLoaded) => {}
            other => panic!("{width}x{height}: {other:?}"),
        }
    }
}

/// A frame cropped to an even width and height is converted into a buffer
/// laid out like the input buffer of the encoder.
#[test]
fn cropped_frame_fits_the_encoder_input() -> eyre::Result<()> {
    const PITCH: usize = 672;
    let frame = frame(659, 493, PixFmt::Mono8);
    let frame = frame.borrow();
    let mut buf = vec![0xEE; PITCH * 492 * 3 / 2];

    #[expect(deprecated, reason = "the encoder lays out its input buffer as NV12")]
    let mut dest = ImageRefMut::<pixel_format::NV12>::new(658, 492, PITCH, &mut buf).unwrap();
    let cropped = frame.roi(0, 0, 658, 492).unwrap();
    cropped.into_pixel_format_dest(&mut dest)?;

    let (rows, _) = buf.as_chunks::<PITCH>();
    for (y, row) in rows.iter().enumerate() {
        for (x, &value) in row[..658].iter().enumerate() {
            // The luma rows, then the chroma rows, which are neutral.
            let expected = if y < 492 { luma(x, y) } else { 128 };
            assert_eq!(value, expected, "at ({x},{y})");
        }
        assert!(row[658..].iter().all(|&b| b == 0xEE), "padding of row {y}");
    }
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

/// The Y, U and V planes of the first frame (4:2:0), decoded by ffmpeg.
fn ffmpeg_yuv420p(path: &Path) -> Result<Vec<u8>> {
    let output = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-pix_fmt", "yuv420p"])
        .args(["-f", "rawvideo", "-"])
        .output()?;
    eyre::ensure!(output.status.success(), "ffmpeg failed");
    Ok(output.stdout)
}

/// With the encoder itself: a frame is saved with its width and height
/// rounded down to even numbers, the picture that remains is the input, and
/// it is gray up to its last column and row.
#[test]
#[ignore = "requires an NVIDIA GPU with NVENC, and ffmpeg"]
fn odd_sizes_are_cropped_to_even() -> Result<()> {
    // The MP4 writer logs the CUDA and NVENC versions and the name of the
    // GPU, which is what one needs to know if the encoder cannot be set up.
    let _logging = env_tracing_logger::init_with_default("info");
    let libs = nvenc::Dynlibs::new()?;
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
        (PixFmt::RGB8, 658, 494),
    ] {
        let what = format!("{pixfmt:?} {width}x{height}");
        let path = dir.path().join(format!("{pixfmt:?}-{width}x{height}.mp4"));
        let fd = std::fs::File::create(&path)?;
        let nv_enc = nvenc::NvEnc::new(&libs)?;
        let mut writer = mp4_writer::Mp4Writer::new(fd, config(false), Some(nv_enc))?;
        let frame = frame(width, height, pixfmt);
        writer.write_dynamic(&frame.borrow(), jiff::Timestamp::new(61, 0)?)?;
        writer.finish()?;

        let saved_width = width as usize / 2 * 2;
        let saved_height = height as usize / 2 * 2;
        assert_eq!(ffprobe_size(&path)?, (saved_width, saved_height), "{what}");

        let decoded = ffmpeg_yuv420p(&path)?;
        let n_luma = saved_width * saved_height;
        assert_eq!(decoded.len(), n_luma * 3 / 2, "{what}");
        let (decoded_luma, decoded_chroma) = decoded.split_at(n_luma);
        for (y, row) in decoded_luma.chunks_exact(saved_width).enumerate() {
            for (x, value) in row.iter().enumerate() {
                assert!(
                    value.abs_diff(luma(x, y)) <= MAX_LUMA_DIFF,
                    "{what}: at ({x},{y}) decoded luma {value}, input {}",
                    luma(x, y)
                );
            }
        }
        // The U plane, then the V plane, each at half the width and height.
        for (i, value) in decoded_chroma.iter().enumerate() {
            let (x, y) = (i % (saved_width / 2), i / (saved_width / 2));
            assert!(
                value.abs_diff(128) <= MAX_CHROMA_DIFF,
                "{what}: chroma sample {x} of row {y} (U rows, then V rows) is {value}"
            );
        }
    }
    Ok(())
}
