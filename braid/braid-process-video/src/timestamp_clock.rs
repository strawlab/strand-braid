// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use eyre::{Result, bail, ensure, eyre};
use jiff::Timestamp;

use braid_types::Data2dDistortedRow;
use frame_source::{
    FrameDataSource, FrameSourceBuilder, OpenedSource,
    h264_source::{H264Source, SeekableH264Source},
};
use strand_cam_remote_control::H264MetadataTimestampSource as Clock;

use crate::{TimestampClock, VideoSourceConfig};
use Clock::{BraidTime, CameraHostReceiveTime};

pub(crate) fn row_time(row: &Data2dDistortedRow, clock: Clock) -> Option<Timestamp> {
    match clock {
        BraidTime => row.timestamp.as_ref().map(Into::into),
        CameraHostReceiveTime => Some((&row.cam_received_timestamp).into()),
    }
}

#[derive(Debug)]
pub(crate) struct Selection {
    clock: Clock,
    evidence: String,
}

pub(crate) fn common_clock(selections: &[Selection]) -> Result<Clock> {
    let first = selections.first().ok_or_else(|| eyre!("No video clocks"))?;
    ensure!(
        selections.iter().all(|s| s.clock == first.clock),
        "Conflicting video clocks. All cameras must use the same clock. {}",
        selections
            .iter()
            .map(|s| s.evidence.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(first.clock)
}

/// The timestamps of all frames of one video. They are read only when the
/// clock has to be identified from them.
pub(crate) struct FrameTimestamps<'a> {
    /// The clock named in the H.264 metadata.
    declared: Option<Clock>,
    kind: &'static str,
    read: Box<dyn FnOnce() -> Result<Vec<Timestamp>> + 'a>,
}

/// Only use the declared clock when the reader actually uses the embedded
/// tags. An alternative time source such as an SRT file has its own timing.
fn embedded_times<H: SeekableH264Source>(reader: &H264Source<H>) -> Option<FrameTimestamps<'_>> {
    let times = reader.misp_timestamps()?;
    Some(FrameTimestamps {
        declared: reader
            .h264_metadata
            .as_ref()
            .and_then(|md| md.timestamp_source),
        kind: "MISP timestamps",
        read: Box::new(move || Ok(times.collect())),
    })
}

/// Timestamps which are not indexed when the file is opened, as the embedded
/// ones are, take another pass over the file. It does not decode the images.
fn reread(config: &VideoSourceConfig) -> Result<Vec<Timestamp>> {
    let filename = &config.filename;
    let mut reader = FrameSourceBuilder::new(filename)
        .timestamp_source(config.timestamp_source.clone())
        .do_decode_h264(false)
        .build_source()?;
    ensure!(
        reader.has_timestamps(),
        "{filename} has no frame timestamps"
    );
    let frame0 = reader
        .frame0_time()
        .ok_or_else(|| eyre!("{filename} has no timestamp for its first frame"))?
        .timestamp();
    reader
        .decode_order_iter()
        .map(|frame| {
            let since_frame0 = frame?.timestamp().unwrap_duration();
            Ok(frame0 + jiff::SignedDuration::try_from(since_frame0)?)
        })
        .collect()
}

pub(crate) fn inspect<'a>(
    input: &'a OpenedSource,
    config: &'a VideoSourceConfig,
) -> (&'a dyn FrameDataSource, FrameTimestamps<'a>) {
    let (reader, embedded): (&dyn FrameDataSource, _) = match input {
        OpenedSource::Mp4(reader) => (reader.as_ref(), embedded_times(reader)),
        OpenedSource::AnnexB(reader) => (reader.as_ref(), embedded_times(reader)),
        OpenedSource::Other(reader) => (reader.as_ref(), None),
    };
    let times = embedded.unwrap_or_else(|| FrameTimestamps {
        declared: None,
        kind: "frame timestamps",
        read: Box::new(|| reread(config)),
    });
    (reader, times)
}

pub(crate) fn identify(
    camera: &str,
    setting: TimestampClock,
    times: FrameTimestamps<'_>,
    rows: &[Data2dDistortedRow],
) -> Result<Selection> {
    let requested = match setting {
        TimestampClock::Automatic => None,
        TimestampClock::BraidTime => Some(BraidTime),
        TimestampClock::CameraHostReceiveTime => Some(CameraHostReceiveTime),
    };
    let (clock, reason) = match (times.declared, requested) {
        (Some(clock), _) => {
            ensure!(
                requested.is_none_or(|r| r == clock),
                "{camera} declares {clock:?} in H.264 metadata, conflicting with timestamp_clock = {setting:?}"
            );
            (clock, "H.264 metadata".to_owned())
        }
        (None, Some(clock)) => (clock, "explicit timestamp_clock".to_owned()),
        (None, None) => infer(camera, times.kind, (times.read)()?, rows)?,
    };
    let evidence = format!("{camera} {clock:?} ({reason})");
    tracing::info!("Video clock for {evidence}");
    Ok(Selection { clock, evidence })
}

// MISP timestamps have microsecond resolution. Compare both clocks at that
// precision, independently of the much wider frame synchronization tolerance.
fn micros(time: Timestamp) -> i128 {
    let ns = time.as_nanosecond();
    (ns + ns.signum() * 500) / 1000
}

fn index(rows: &[Data2dDistortedRow], clock: Clock) -> Vec<(i128, i64)> {
    let mut times: Vec<_> = rows
        .iter()
        .filter_map(|row| row_time(row, clock).map(|time| (micros(time), row.frame)))
        .collect();
    times.sort_unstable();
    times.dedup(); // Multiple detections can belong to the same image.
    times
}

fn nearest(times: &[(i128, i64)], t: i128) -> Option<(u128, i64)> {
    let i = times.partition_point(|&(time, _)| time < t);
    times[i.saturating_sub(1)..(i + 1).min(times.len())]
        .iter()
        .map(|&(time, frame)| (time.abs_diff(t), frame))
        .min()
}

fn infer(
    camera: &str,
    kind: &str,
    times: Vec<Timestamp>,
    rows: &[Data2dDistortedRow],
) -> Result<(Clock, String)> {
    const LIMIT_US: u128 = 10;
    const HINT: &str = r#"Check the recording or set timestamp_clock = "braid_time" or "camera_host_receive_time" at the top of the TOML file."#;
    let braid = index(rows, BraidTime);
    let receive = index(rows, CameraHostReceiveTime);
    let mut count = 0;
    let mut chosen = None;
    let mut max_error = 0;
    let mut ambiguous = None;
    for (i, time) in times.into_iter().enumerate() {
        let t = micros(time);
        let (r, rf) = nearest(&receive, t).ok_or_else(|| eyre!("No receive times for {camera}"))?;
        let b = nearest(&braid, t);
        let detail = || {
            format!(
                "{camera} sample {i}, Braid time {}, camera receive time {r} µs (frame {rf})",
                b.map_or_else(
                    || "unavailable".to_string(),
                    |(d, f)| format!("{d} µs (frame {f})")
                )
            )
        };
        count += 1;
        let delta = b.map_or(r, |(d, _)| d.min(r));
        ensure!(
            delta <= LIMIT_US,
            "Neither clock matches within {LIMIT_US} µs. {}. {HINT}",
            detail()
        );
        max_error = max_error.max(delta);
        let clock = match b {
            Some((d, f)) if d == r => {
                if f != rf && ambiguous.is_none() {
                    ambiguous = Some(detail());
                }
                continue;
            }
            Some((d, _)) if d < r => BraidTime,
            _ => CameraHostReceiveTime,
        };
        if let Some(previous) = chosen
            && previous != clock
        {
            bail!(
                "Inconsistent clock evidence. Earlier samples favored {previous:?}. {}. {HINT}",
                detail()
            );
        }
        chosen = Some(clock);
    }
    ensure!(
        count >= 2,
        "{camera} has only {count} timestamp samples. {HINT}"
    );
    if chosen.is_none()
        && let Some(detail) = ambiguous
    {
        bail!("Equally close clocks select different frames. {detail}. {HINT}");
    }
    // With identical assignments either clock works. Receive time is always present.
    Ok((
        chosen.unwrap_or(CameraHostReceiveTime),
        format!("{count} {kind}, maximum difference {max_error} µs"),
    ))
}
