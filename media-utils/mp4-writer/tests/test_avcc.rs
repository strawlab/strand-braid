// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `avcC` box of each MP4 file we write carries the chroma format and bit
//! depths (ISO/IEC 14496-15, 5.3.3.1) for every profile but Baseline, Main
//! and Extended.

use std::path::Path;

use eyre::Result;
use machine_vision_formats::PixFmt;
use strand_cam_remote_control::{Mp4Codec, Mp4RecordingConfig};
use strand_dynamic_frame::DynamicFrameOwned;

mod common;

const WIDTH: u32 = 32;
const HEIGHT: u32 = 16;

fn write_mp4(path: &Path, codec: Mp4Codec, pixfmt: PixFmt) -> Result<()> {
    let stride = WIDTH as usize * pixfmt.bits_per_pixel() as usize / 8;
    let buf = (0..stride * HEIGHT as usize).map(|i| i as u8).collect();
    let frame = DynamicFrameOwned::from_buf(WIDTH, HEIGHT, stride, buf, pixfmt).unwrap();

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
    writer.write_dynamic(&frame.borrow(), jiff::Timestamp::new(61, 0).unwrap())?;
    writer.finish()?;
    Ok(())
}

/// The `avcC` box of the only video track, as read by the mp4 crate.
fn read_avcc(path: &Path) -> Result<mp4::AvcCBox> {
    let size = std::fs::metadata(path)?.len();
    let reader = std::io::BufReader::new(std::fs::File::open(path)?);
    let mp4 = mp4::Mp4Reader::read_header(reader, size)?;
    assert_eq!(mp4.tracks().len(), 1);
    let track = mp4.tracks().values().next().unwrap();
    let avc1 = track.trak.mdia.minf.stbl.stsd.avc1.as_ref().unwrap();
    Ok(avc1.avcc.clone())
}

/// The `avcC` box of `path`, with header, found by searching the bytes for
/// its type, without the mp4 crate.
fn raw_avcc(path: &Path) -> Result<Vec<u8>> {
    let data = std::fs::read(path)?;
    let pos = data
        .windows(4)
        .position(|w| w == b"avcC")
        .expect("no avcC box");
    let start = pos - 4;
    let size = u32::from_be_bytes(data[start..pos].try_into().unwrap()) as usize;
    Ok(data[start..start + size].to_vec())
}

/// Check the `avcC` box written for `pixfmt` with `codec`: H.264 profile
/// `profile_idc`, and the extension bytes `ext` (None if there are none).
fn check(codec: Mp4Codec, pixfmt: PixFmt, profile_idc: u8, ext: Option<[u8; 4]>) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("movie.mp4");
    write_mp4(&path, codec.clone(), pixfmt)?;
    let what = format!("{codec:?} {pixfmt:?}");

    // The bytes as written: header (8), version, profile, compatibility,
    // level, length size, 1 SPS, then the PPS and the extension.
    let raw = raw_avcc(&path)?;
    assert_eq!(raw[9], profile_idc, "{what}");
    let sps_len = u16::from_be_bytes([raw[14], raw[15]]) as usize;
    let pps_count_at = 16 + sps_len;
    assert_eq!(raw[pps_count_at], 1, "{what}");
    let pps_len = u16::from_be_bytes([raw[pps_count_at + 1], raw[pps_count_at + 2]]) as usize;
    let rest = &raw[pps_count_at + 3 + pps_len..];
    match ext {
        Some(ext) => assert_eq!(rest, ext, "{what}"),
        None => assert!(rest.is_empty(), "{what}: {rest:?}"),
    }

    // And as read back.
    let avcc = read_avcc(&path)?;
    assert_eq!(avcc.avc_profile_indication, profile_idc, "{what}");
    let read_ext = avcc.high_profile_ext.map(|e| {
        assert!(e.sequence_parameter_set_exts.is_empty());
        [
            e.chroma_format | 0xFC,
            e.bit_depth_luma_minus8 | 0xF8,
            e.bit_depth_chroma_minus8 | 0xF8,
            0,
        ]
    });
    assert_eq!(read_ext, ext, "{what}");

    // And as read by a parser which shares no code with the one which wrote
    // it.
    let (moov, _) = common::parse_independently(&std::fs::read(&path)?);
    let stsd = &common::only_track(&moov).mdia.minf.stbl.stsd;
    let [mp4_atom::Codec::Avc1(avc1)] = stsd.codecs.as_slice() else {
        panic!(
            "{what}: expected one avc1 sample entry, found {:?}",
            stsd.codecs
        );
    };
    let avcc = &avc1.avcc;
    assert_eq!(avcc.avc_profile_indication, profile_idc, "{what}");
    assert_eq!(avcc.length_size, 4, "{what}");
    let independent_ext = avcc.ext.as_ref().map(|e| {
        assert!(e.sequence_parameter_sets_ext.is_empty());
        [
            e.chroma_format | 0xFC,
            (e.bit_depth_luma - 8) | 0xF8,
            (e.bit_depth_chroma - 8) | 0xF8,
            0,
        ]
    });
    assert_eq!(independent_ext, ext, "{what}");
    Ok(())
}

#[test]
fn less_avc_mono8_is_high_monochrome() -> Result<()> {
    // High profile, chroma_format 0, 8 bit.
    check(
        Mp4Codec::H264LessAvc,
        PixFmt::Mono8,
        100,
        Some([0xFC, 0xF8, 0xF8, 0x00]),
    )
}

#[test]
fn less_avc_lossless_rgb_is_444() -> Result<()> {
    // High 4:4:4 Predictive, chroma_format 3, 8 bit.
    check(
        Mp4Codec::H264LessAvcLosslessRgb,
        PixFmt::RGB8,
        244,
        Some([0xFF, 0xF8, 0xF8, 0x00]),
    )
}

#[test]
fn less_avc_rgb_420_is_baseline_without_extension() -> Result<()> {
    check(Mp4Codec::H264LessAvc, PixFmt::RGB8, 66, None)
}
