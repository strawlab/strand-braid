// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! An RGB8 FMF file converted with `--encoder less-avc-lossless-rgb` gives an
//! MP4 file which ffmpeg decodes to exactly the input frames, each with its
//! capture time.

use std::path::Path;

use eyre::{Context, Result};
use frame_source::FrameDataSource;
use machine_vision_formats::{owned::OImage, pixel_format::RGB8};

const WIDTH: u32 = 33;
const HEIGHT: u32 = 17;
/// Rows have slack after the visible pixels.
const STRIDE: usize = WIDTH as usize * 3 + 7;
const N_FRAMES: usize = 5;

/// Pseudo-random RGB8 frames, in which R, G and B differ from each other and
/// from pixel to pixel and frame to frame.
fn frames() -> Vec<OImage<RGB8>> {
    let mut state = 0x2545_f491_u32;
    let mut next = move || {
        // xorshift32
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 24) as u8
    };
    (0..N_FRAMES)
        .map(|_| {
            let buf = (0..STRIDE * HEIGHT as usize).map(|_| next()).collect();
            OImage::new(WIDTH, HEIGHT, STRIDE, buf).unwrap()
        })
        .collect()
}

/// The visible bytes of `frames`, packed as ffmpeg's rgb24.
fn packed(frames: &[OImage<RGB8>]) -> Vec<u8> {
    use machine_vision_formats::ImageData;
    let row_len = WIDTH as usize * 3;
    frames
        .iter()
        .flat_map(|frame| {
            frame
                .image_data()
                .chunks(STRIDE)
                .flat_map(move |row| &row[..row_len])
        })
        .copied()
        .collect()
}

fn decode_rgb24(path: &Path) -> Result<Vec<u8>> {
    let args = [
        "-v",
        "error",
        "-i",
        path.to_str().unwrap(),
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-",
    ];
    let output = std::process::Command::new("ffmpeg")
        .args(args)
        .output()
        .with_context(|| format!("When running: ffmpeg {args:?}"))?;
    if !output.status.success() {
        eyre::bail!("ffmpeg failed: {}", String::from_utf8_lossy(&output.stderr));
    }
    Ok(output.stdout)
}

#[test]
fn fmf_rgb8_to_lossless_mp4() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("input.fmf");
    let output = dir.path().join("output.mp4");

    let frames = frames();
    let start = jiff::Timestamp::new(1_700_000_000, 0).unwrap();
    {
        let mut writer = fmf::FMFWriter::new(std::fs::File::create(&input)?)?;
        for (i, frame) in frames.iter().enumerate() {
            let ts = start + jiff::SignedDuration::from_millis(10 * i as i64);
            writer.write(frame, ts)?;
        }
        writer.close()?;
    }

    let args = [
        "strand-convert",
        "-i",
        input.to_str().unwrap(),
        "-o",
        output.to_str().unwrap(),
        "--no-progress",
        "--encoder",
        "less-avc-lossless-rgb",
    ];
    strand_convert::run_cli(clap::Parser::try_parse_from(args)?)?;

    let decoded = decode_rgb24(&output)?;
    let expected = packed(&frames);
    assert_eq!(
        decoded.len(),
        expected.len(),
        "wrong number of decoded bytes"
    );
    assert!(decoded == expected, "decoded frames differ from the input");

    let mut src = frame_source::FrameSourceBuilder::new(&output)
        .do_decode_h264(false)
        .timestamp_source(frame_source::TimestampSource::MispMicrosectime)
        .build_h264_in_mp4_source()?;
    let mut n_timestamped = 0;
    for frame in src.decode_order_iter() {
        frame?;
        n_timestamped += 1;
    }
    assert_eq!(n_timestamped, N_FRAMES);
    Ok(())
}
