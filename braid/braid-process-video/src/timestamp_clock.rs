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
    // The largest difference of any frame, for each of the clocks.
    let (mut max_braid, mut max_receive) = (0, 0);
    let mut ambiguous = None;
    let mut inconsistent = None;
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
        max_braid = max_braid.max(b.map_or(u128::MAX, |(d, _)| d));
        max_receive = max_receive.max(r);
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
        match chosen {
            Some(previous) if previous != clock => {
                inconsistent.get_or_insert_with(|| {
                    format!("Earlier samples favored {previous:?}. {}", detail())
                });
            }
            _ => chosen = Some(clock),
        }
    }
    ensure!(
        count >= 2,
        "{camera} has only {count} timestamp samples. {HINT}"
    );
    // In a long video, some timestamps from one clock are by chance closer to a
    // time of the other. But only the right clock matches all of them.
    let clock = match (max_braid <= LIMIT_US, max_receive <= LIMIT_US) {
        (true, false) => BraidTime,
        (false, true) => CameraHostReceiveTime,
        _ => {
            if let Some(detail) = inconsistent {
                bail!("Inconsistent clock evidence. {detail}. {HINT}");
            }
            if chosen.is_none()
                && let Some(detail) = ambiguous
            {
                bail!("Equally close clocks select different frames. {detail}. {HINT}");
            }
            // With identical assignments either clock works. Receive time is always present.
            chosen.unwrap_or(CameraHostReceiveTime)
        }
    };
    let max_error = match clock {
        BraidTime => max_braid,
        CameraHostReceiveTime => max_receive,
    };
    Ok((
        clock,
        format!("{count} {kind}, maximum difference {max_error} µs"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use TimestampClock::Automatic;

    #[test]
    fn global_setting_defaults_to_automatic() -> Result<()> {
        for (setting, expected) in [
            ("", Automatic),
            ("timestamp_clock = 'automatic'", Automatic),
            ("timestamp_clock = 'braid_time'", TimestampClock::BraidTime),
            (
                "timestamp_clock = 'camera_host_receive_time'",
                TimestampClock::CameraHostReceiveTime,
            ),
        ] {
            let config: crate::BraidRetrackVideoConfig =
                toml::from_str(&format!("{setting}\noutput = []"))?;
            assert_eq!(config.timestamp_clock, expected);
        }
        Ok(())
    }

    fn rows() -> Vec<Data2dDistortedRow> {
        // At 40 Hz, a delayed camera receive time nearly coincides with
        // the next exposure. Two points in frame 531 still mean one image.
        let csv = "camn,frame,timestamp,cam_received_timestamp,device_timestamp,block_id,x,y,area,slope,eccentricity,frame_pt_idx,cur_val,mean_val,sumsqf_val
1,531,1.000,1.024998,,,10,10,3,1,1,0,0,0,0
1,531,1.000,1.024998,,,20,20,3,1,1,1,0,0,0
1,532,1.025,1.049,,,10,10,3,1,1,0,0,0,0
1,533,1.050,1.074,,,10,10,3,1,1,0,0,0,0";
        csv::Reader::from_reader(csv.as_bytes())
            .deserialize()
            .map(|row| row.unwrap())
            .collect()
    }

    fn video(us: &[i64]) -> FrameTimestamps<'_> {
        FrameTimestamps {
            declared: None,
            kind: "MISP timestamps",
            read: Box::new(|| {
                Ok(us
                    .iter()
                    .map(|&t| Timestamp::from_microsecond(t).unwrap())
                    .collect())
            }),
        }
    }

    #[test]
    fn timestamps_are_read_only_to_identify_the_clock() -> Result<()> {
        let unreadable = || FrameTimestamps {
            read: Box::new(|| bail!("unreadable")),
            ..video(&[])
        };
        for (setting, clock) in [
            (TimestampClock::BraidTime, BraidTime),
            (TimestampClock::CameraHostReceiveTime, CameraHostReceiveTime),
        ] {
            assert_eq!(identify("cam", setting, unreadable(), &[])?.clock, clock);
        }
        let error = identify("cam", Automatic, unreadable(), &[]).unwrap_err();
        assert_eq!(error.to_string(), "unreadable");
        Ok(())
    }

    #[test]
    fn exact_matches_beat_a_nearby_wrong_frame() -> Result<()> {
        let rows = rows();
        let selection = identify("cam", Automatic, video(&[1_025_000, 1_050_000]), &rows)?;
        assert_eq!(selection.clock, BraidTime);
        assert_eq!(
            nearest(&index(&rows, selection.clock), 1_025_000),
            Some((0, 532))
        );
        assert_eq!(
            nearest(&index(&rows, CameraHostReceiveTime), 1_025_000),
            Some((2, 531))
        );
        Ok(())
    }

    #[test]
    fn converted_video_and_precision_limit() -> Result<()> {
        let rows = rows();
        let receive = identify("cam", Automatic, video(&[1_049_007, 1_074_010]), &rows)?;
        assert_eq!(receive.clock, CameraHostReceiveTime);
        let late = || video(&[1_049_007, 1_074_011]);
        let error = identify("cam", Automatic, late(), &rows)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("11 µs") && error.contains("timestamp_clock"),
            "{error}"
        );
        assert_eq!(
            identify("cam", TimestampClock::CameraHostReceiveTime, late(), &rows)?.clock,
            CameraHostReceiveTime
        );
        Ok(())
    }

    #[test]
    fn reject_insufficient_ambiguous_and_inconsistent_evidence() {
        for times in [
            &[1_025_000][..],
            &[1_024_999, 1_024_999],
            // The first matches only Braid time, the last only receive time.
            &[1_000_000, 1_074_000],
        ] {
            assert!(identify("cam", Automatic, video(times), &rows()).is_err());
        }
    }

    #[test]
    fn chance_matches_of_the_other_clock_do_not_matter() -> Result<()> {
        // 1.025000 is exactly the Braid time of frame 532, and 2 µs from the
        // time at which frame 531 was received.
        let times = [1_025_000, 1_049_000, 1_074_000];
        let selection = identify("cam", Automatic, video(&times), &rows())?;
        assert_eq!(selection.clock, CameraHostReceiveTime);
        assert!(selection.evidence.contains("maximum difference 2 µs"));
        Ok(())
    }

    #[test]
    fn metadata_is_authoritative_and_cameras_must_agree() -> Result<()> {
        let tagged = || FrameTimestamps {
            declared: Some(BraidTime),
            ..video(&[1_025_000])
        };
        let a = identify("left", Automatic, tagged(), &rows())?;
        assert_eq!(a.clock, BraidTime);
        assert!(
            identify(
                "left",
                TimestampClock::CameraHostReceiveTime,
                tagged(),
                &rows()
            )
            .is_err()
        );
        let b = identify("right", Automatic, video(&[1_049_000, 1_074_000]), &rows())?;
        let error = common_clock(&[a, b]).unwrap_err().to_string();
        assert!(
            error.contains("left BraidTime") && error.contains("right CameraHostReceiveTime"),
            "{error}"
        );
        Ok(())
    }
}
