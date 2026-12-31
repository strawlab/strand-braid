// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The container timing and the sample tables of the MP4 files we write, as
//! read by an MP4 parser which shares no code with the one we write with (see
//! [`common`]).

use jiff::SignedDuration;
use machine_vision_formats::pixel_format::RGB8;
use mp4_atom::{Codec, Stbl, StszSamples};

use frame_source::{FrameDataSource, h264_source::SeekRead};
use strand_cam_remote_control::{Mp4Codec, Mp4RecordingConfig};
use strand_dynamic_frame::DynamicFrameOwned;

mod common;

const W: u32 = 32;
const H: u32 = 16;
/// The timescale `mp4-writer` uses for the movie and for the track.
const TIMESCALE: u32 = 90_000;
/// The interval between frames: 40 ms, 25 fps.
const INTERVAL: SignedDuration = SignedDuration::from_millis(40);
/// [`INTERVAL`] in [`TIMESCALE`] ticks. 40 ms is a whole number of them.
const INTERVAL_TICKS: u32 = 3600;

fn new_writer<T>(fd: T, codec: Mp4Codec) -> mp4_writer::Mp4Writer<'static, T>
where
    T: std::io::Write + std::io::Seek,
{
    let cfg = Mp4RecordingConfig {
        codec,
        max_framerate: Default::default(),
        h264_metadata: None,
    };
    mp4_writer::Mp4Writer::new(
        fd,
        cfg,
        #[cfg(feature = "nv-encode")]
        None,
    )
    .unwrap()
}

fn start_time() -> jiff::Timestamp {
    jiff::Timestamp::new(60 * 60, 0).unwrap()
}

/// An MP4 file of `n_frames` frames encoded in presentation order.
fn write_in_order(n_frames: usize) -> Vec<u8> {
    const STRIDE: usize = W as usize * 3;
    let mut mp4_buf = Vec::new();
    let mut wtr = new_writer(std::io::Cursor::new(&mut mp4_buf), Mp4Codec::H264LessAvc);
    for fno in 0..n_frames {
        // A different image each frame, so the samples differ in size.
        let image_data = (0..STRIDE * H as usize)
            .map(|i| (i * (fno + 1)) as u8)
            .collect();
        let frame = DynamicFrameOwned::from_static(
            machine_vision_formats::owned::OImage::<RGB8>::new(W, H, STRIDE, image_data).unwrap(),
        );
        let ts = start_time() + INTERVAL * fno as i32;
        wtr.write_dynamic(&frame.borrow(), ts).unwrap();
    }
    wtr.finish().unwrap();
    drop(wtr);
    mp4_buf
}

/// Copy the samples of the MP4 file `src` into a new one, giving sample `i`
/// the composition offset `offsets_ticks[i]`.
fn remux_with_offsets(src: Vec<u8>, offsets_ticks: &[u32]) -> Vec<u8> {
    let size = src.len() as u64;
    let rdr: Box<dyn SeekRead + Send> =
        Box::new(std::io::BufReader::new(std::io::Cursor::new(src)));
    let mut src = frame_source::mp4_source::from_reader_with_timestamp_source(
        mp4::Mp4Reader::read_header(rdr, size).unwrap(),
        false, // the H.264 is copied, not decoded
        frame_source::TimestampSource::BestGuess,
        None,
        false,
        None,
    )
    .unwrap();

    let mut mp4_buf = Vec::new();
    let mut wtr = new_writer(std::io::Cursor::new(&mut mp4_buf), Mp4Codec::H264RawStream);
    let mut n_written = 0;
    for frame in src.decode_order_iter() {
        let frame = frame.unwrap();
        let frame_source::ImageData::EncodedH264(encoded) = frame.image() else {
            panic!("expected H.264 data");
        };
        let offset = INTERVAL * offsets_ticks[frame.idx()] as i32 / INTERVAL_TICKS as i32;
        wtr.write_h264_buf_passthrough(
            &encoded.data,
            W,
            H,
            INTERVAL.try_into().unwrap(),
            offset,
            start_time() + frame.timestamp().unwrap_duration(),
            true,
        )
        .unwrap();
        n_written += 1;
    }
    assert_eq!(n_written, offsets_ticks.len());
    wtr.finish().unwrap();
    drop(wtr);
    mp4_buf
}

/// The decode duration of each sample, from the run-length coded `stts`.
fn decode_durations(stbl: &Stbl) -> Vec<u32> {
    stbl.stts
        .entries
        .iter()
        .flat_map(|e| std::iter::repeat_n(e.sample_delta, e.sample_count as usize))
        .collect()
}

/// The composition offset of each sample, from the run-length coded `ctts`.
fn composition_offsets(stbl: &Stbl) -> Option<Vec<i64>> {
    let ctts = stbl.ctts.as_ref()?;
    Some(
        ctts.entries
            .iter()
            .flat_map(|e| std::iter::repeat_n(e.sample_offset, e.sample_count as usize))
            .collect(),
    )
}

/// The offset in the file and the size of each sample, from `stsz`, `stsc` and
/// `stco` or `co64`.
fn sample_ranges(stbl: &Stbl) -> Vec<(u64, u64)> {
    let sizes: Vec<u64> = match &stbl.stsz.samples {
        StszSamples::Identical { count, size } => vec![*size as u64; *count as usize],
        StszSamples::Different { sizes } => sizes.iter().map(|s| *s as u64).collect(),
    };
    let chunk_offsets: Vec<u64> = match (&stbl.stco, &stbl.co64) {
        (Some(stco), None) => stco.entries.iter().map(|o| *o as u64).collect(),
        (None, Some(co64)) => co64.entries.clone(),
        other => panic!("expected exactly one of stco and co64, found {other:?}"),
    };

    let mut ranges = Vec::with_capacity(sizes.len());
    let mut sizes = sizes.into_iter();
    for (i, chunk_offset) in chunk_offsets.iter().enumerate() {
        // Chunk numbers start at 1. The entry for a chunk is the last one
        // which starts at or before it.
        let chunk_number = i as u32 + 1;
        let entry = stbl
            .stsc
            .entries
            .iter()
            .rev()
            .find(|e| e.first_chunk <= chunk_number)
            .expect("no stsc entry for a chunk");
        assert_eq!(entry.sample_description_index, 1);
        let mut offset = *chunk_offset;
        for _ in 0..entry.samples_per_chunk {
            let size = sizes.next().expect("stsc has more samples than stsz");
            ranges.push((offset, size));
            offset += size;
        }
    }
    assert_eq!(sizes.next(), None, "stsz has more samples than stsc");
    ranges
}

/// What every file we write has in common. Returns the number of samples.
///
/// Each of the three ways the file counts its samples (`stts`, `stsz`, and
/// `stsc` with the chunk offsets) gives the same number. Each sample is inside
/// an `mdat` box and is nothing but NAL units, each behind a length of the
/// size the `avcC` box declares. The durations in the three headers agree
/// with the sample table.
fn check_structure(data: &[u8]) -> usize {
    let (moov, mdat_payloads) = common::parse_independently(data);
    let trak = common::only_track(&moov);
    let mdia = &trak.mdia;
    let stbl = &mdia.minf.stbl;

    let durations = decode_durations(stbl);
    let ranges = sample_ranges(stbl);
    assert_eq!(durations.len(), ranges.len());
    if let Some(offsets) = composition_offsets(stbl) {
        assert_eq!(offsets.len(), ranges.len());
    }

    assert_eq!(stbl.stsd.codecs.len(), 1);
    let Codec::Avc1(avc1) = &stbl.stsd.codecs[0] else {
        panic!(
            "expected an avc1 sample entry, found {:?}",
            stbl.stsd.codecs
        );
    };
    assert_eq!(
        (avc1.visual.width as u32, avc1.visual.height as u32),
        (W, H)
    );
    assert_eq!(avc1.avcc.sequence_parameter_sets.len(), 1);
    assert_eq!(avc1.avcc.picture_parameter_sets.len(), 1);
    let length_size = avc1.avcc.length_size as usize;
    assert_eq!(length_size, 4);

    for (i, (offset, size)) in ranges.iter().enumerate() {
        assert!(
            mdat_payloads
                .iter()
                .any(|(start, len)| start <= offset && offset + size <= start + len),
            "sample {i} at {offset}, {size} bytes, is not inside an mdat box"
        );
        let mut sample = &data[*offset as usize..(*offset + *size) as usize];
        let mut n_nals = 0;
        while !sample.is_empty() {
            let (len, rest) = sample
                .split_first_chunk::<4>()
                .unwrap_or_else(|| panic!("sample {i}: truncated NAL unit length"));
            let len = u32::from_be_bytes(*len) as usize;
            assert!(
                len > 0 && len <= rest.len(),
                "sample {i}: NAL unit length {len}"
            );
            // forbidden_zero_bit
            assert_eq!(rest[0] & 0x80, 0, "sample {i}: not a NAL unit header");
            sample = &rest[len..];
            n_nals += 1;
        }
        assert!(n_nals > 0, "sample {i} is empty");
    }

    // Key frames are numbered from 1, in increasing order.
    if let Some(stss) = &stbl.stss {
        assert!(stss.entries.is_sorted_by(|a, b| a < b));
        assert!(stss.entries.first().is_none_or(|first| *first >= 1));
        assert!(
            stss.entries
                .last()
                .is_none_or(|last| *last as usize <= ranges.len())
        );
    }

    assert_eq!(moov.mvhd.timescale, TIMESCALE);
    assert_eq!(mdia.mdhd.timescale, TIMESCALE);
    let media_duration: u64 = durations.iter().map(|d| *d as u64).sum();
    assert_eq!(mdia.mdhd.duration, Some(media_duration));
    // The movie and the track have the same timescale, so the same numbers.
    assert_eq!(trak.tkhd.duration, Some(media_duration));
    assert_eq!(moov.mvhd.duration, Some(media_duration));

    ranges.len()
}

/// A stream encoded in presentation order has a constant `stts`, no
/// composition offsets to speak of and no edit list.
#[test]
fn in_order_stream_as_read_by_mp4_atom() {
    const N_FRAMES: usize = 20;
    let data = write_in_order(N_FRAMES);
    assert_eq!(check_structure(&data), N_FRAMES);

    let (moov, _) = common::parse_independently(&data);
    let trak = common::only_track(&moov);
    let stbl = &trak.mdia.minf.stbl;

    assert_eq!(decode_durations(stbl), vec![INTERVAL_TICKS; N_FRAMES]);
    if let Some(offsets) = composition_offsets(stbl) {
        assert_eq!(offsets, vec![0; N_FRAMES]);
    }
    assert!(
        trak.edts.as_ref().is_none_or(|edts| edts.elst.is_none()),
        "an in-order stream needs no edit list: {:?}",
        trak.edts
    );
    assert_eq!(stbl.cslg, None);
}

/// A reordered stream keeps the composition offsets it was given, and has an
/// edit list which hides its lead-in.
#[test]
fn reordered_stream_as_read_by_mp4_atom() {
    // The frames in decode order, by their place in presentation order: one
    // frame, then groups of a frame and the two shown before it, as from an
    // encoder making two B-frames in a row.
    const PRESENTATION_ORDER: [u32; 13] = [0, 3, 1, 2, 6, 4, 5, 9, 7, 8, 12, 10, 11];
    // A frame is decoded before it is shown. The frames decoded third and
    // fourth are shown second and third, so everything is shown one interval
    // later than its place in presentation order says: that is the lead-in.
    const LEAD_IN: u32 = 1;
    let n_frames = PRESENTATION_ORDER.len();
    let offsets_ticks: Vec<u32> = PRESENTATION_ORDER
        .iter()
        .enumerate()
        .map(|(decode_idx, presentation_idx)| {
            (presentation_idx + LEAD_IN - decode_idx as u32) * INTERVAL_TICKS
        })
        .collect();

    let data = remux_with_offsets(write_in_order(n_frames), &offsets_ticks);
    assert_eq!(check_structure(&data), n_frames);

    let (moov, _) = common::parse_independently(&data);
    let trak = common::only_track(&moov);
    let stbl = &trak.mdia.minf.stbl;

    assert_eq!(decode_durations(stbl), vec![INTERVAL_TICKS; n_frames]);
    let expected_offsets: Vec<i64> = offsets_ticks.iter().map(|o| *o as i64).collect();
    assert_eq!(composition_offsets(stbl), Some(expected_offsets));

    // One edit: the whole of the media, from where the first frame is shown,
    // at normal speed.
    let elst = trak
        .edts
        .as_ref()
        .and_then(|edts| edts.elst.as_ref())
        .expect("a reordered stream needs an edit list");
    assert_eq!(elst.entries.len(), 1, "{elst:?}");
    let edit = &elst.entries[0];
    assert_eq!(edit.media_time, Some((LEAD_IN * INTERVAL_TICKS) as u64));
    assert_eq!(
        edit.segment_duration,
        (n_frames as u32 * INTERVAL_TICKS) as u64
    );
    assert_eq!(
        (edit.media_rate.integer(), edit.media_rate.decimal()),
        (1, 0)
    );

    // Every composition offset is non-negative, which is what `cslg` is there
    // to say otherwise.
    assert_eq!(stbl.cslg, None);
}
