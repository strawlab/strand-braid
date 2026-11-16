// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! RGB8 frames saved with `Mp4Codec::H264LessAvcLosslessRgb` decode (with
//! ffmpeg) to exactly the input, while `Mp4Codec::H264LessAvc` stays 4:2:0.

use std::path::Path;

use eyre::{Context, Result};
use machine_vision_formats::PixFmt;
use strand_cam_remote_control::{Mp4Codec, Mp4RecordingConfig};
use strand_dynamic_frame::DynamicFrameOwned;

const N_FRAMES: usize = 3;

/// Interleaved RGB8 data, `stride` bytes per row, in which R, G and B differ
/// from each other, from pixel to pixel and from frame to frame. Padding bytes
/// are junk, which must not reach the output.
fn rgb_frame(width: u32, height: u32, stride: usize, frame_idx: usize) -> DynamicFrameOwned {
    let mut state = 0x9e37_79b9_u32.wrapping_mul(frame_idx as u32 + 1);
    let mut next = move || {
        // xorshift32
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 24) as u8
    };
    let buf: Vec<u8> = (0..stride * height as usize).map(|_| next()).collect();
    DynamicFrameOwned::from_buf(width, height, stride, buf, PixFmt::RGB8).unwrap()
}

/// The visible RGB bytes of `frame`, packed without row padding.
fn packed_rgb(frame: &DynamicFrameOwned) -> Vec<u8> {
    let frame = frame.borrow();
    let row_len = frame.width() as usize * 3;
    let image = frame
        .as_static::<machine_vision_formats::pixel_format::RGB8>()
        .unwrap();
    use machine_vision_formats::{ImageData, Stride};
    image
        .image_data()
        .chunks(image.stride())
        .take(frame.height() as usize)
        .flat_map(|row| &row[..row_len])
        .copied()
        .collect()
}

fn write_mp4(path: &Path, codec: Mp4Codec, frames: &[DynamicFrameOwned]) -> Result<()> {
    let cfg = Mp4RecordingConfig {
        codec,
        max_framerate: Default::default(),
        h264_metadata: None,
    };
    let fd = std::fs::File::create(path)?;
    #[cfg(feature = "nv-encode")]
    let mut writer = mp4_writer::Mp4Writer::new(fd, cfg, None)?;
    #[cfg(not(feature = "nv-encode"))]
    let mut writer = mp4_writer::Mp4Writer::new(fd, cfg)?;
    let start = jiff::Timestamp::new(61, 0).unwrap();
    for (i, frame) in frames.iter().enumerate() {
        let ts = start + jiff::SignedDuration::from_millis(10 * i as i64);
        writer.write_dynamic(&frame.borrow(), ts)?;
    }
    writer.finish()?;
    Ok(())
}

fn run(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("When running: {program} {args:?}"))?;
    if !output.status.success() {
        eyre::bail!(
            "'{program} {}' failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(output.stdout)
}

/// `profile,pix_fmt,color_range,color_space` of the video stream, per ffprobe
/// (which prints them in this order whatever order they are asked for).
fn probe(path: &Path) -> Result<String> {
    let out = run(
        "ffprobe",
        &[
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=profile,pix_fmt,color_space,color_range",
            "-of",
            "csv=p=0",
            path.to_str().unwrap(),
        ],
    )?;
    Ok(String::from_utf8(out)?.trim().to_string())
}

/// All frames decoded by ffmpeg as packed rgb24.
fn decode_rgb24(path: &Path) -> Result<Vec<u8>> {
    run(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-i",
            path.to_str().unwrap(),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ],
    )
}

#[test]
fn lossless_rgb_roundtrip_with_ffmpeg() -> Result<()> {
    let tmpdir = tempfile::tempdir()?;

    // (width, height, stride): macroblock-aligned and not, odd sizes, a
    // single pixel, and rows with slack after the visible pixels.
    let sizes = [
        (640u32, 480u32, 640 * 3),
        (32, 32, 32 * 3),
        (30, 30, 30 * 3),
        (17, 9, 17 * 3 + 5),
        (1, 1, 3),
        (33, 17, 64 * 3),
    ];

    for (width, height, stride) in sizes {
        let frames: Vec<_> = (0..N_FRAMES)
            .map(|i| rgb_frame(width, height, stride, i))
            .collect();
        let expected: Vec<u8> = frames.iter().flat_map(packed_rgb).collect();

        let path = tmpdir.path().join(format!("rgb-{width}x{height}.mp4"));
        write_mp4(&path, Mp4Codec::H264LessAvcLosslessRgb, &frames)?;

        assert_eq!(
            probe(&path)?,
            "High 4:4:4 Predictive,gbrp,pc,gbr",
            "{width}x{height}"
        );
        let decoded = decode_rgb24(&path)?;
        assert_eq!(
            decoded.len(),
            expected.len(),
            "{width}x{height}: wrong number of decoded bytes"
        );
        assert!(decoded == expected, "{width}x{height}: decoded != input");

        // The timestamps are recovered as for any other MP4 we write.
        let src = frame_source::FrameSourceBuilder::new(&path)
            .do_decode_h264(false)
            .timestamp_source(frame_source::TimestampSource::MispMicrosectime)
            .build_source()?;
        assert_eq!(
            src.frame0_time().unwrap().timestamp(),
            jiff::Timestamp::new(61, 0).unwrap()
        );
    }
    Ok(())
}

#[test]
fn default_less_avc_keeps_rgb_as_420() -> Result<()> {
    let tmpdir = tempfile::tempdir()?;
    let frames = [rgb_frame(32, 32, 32 * 3, 0)];
    let path = tmpdir.path().join("rgb-default.mp4");
    write_mp4(&path, Mp4Codec::H264LessAvc, &frames)?;
    let probed = probe(&path)?;
    // less-avc writes 4:2:0 YCbCr as full range, which ffmpeg calls yuvj420p.
    assert!(probed.starts_with("Baseline,yuvj420p,"), "{probed}");
    Ok(())
}
