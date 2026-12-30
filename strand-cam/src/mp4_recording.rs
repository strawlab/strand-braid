// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{path::PathBuf, sync::Arc};

use eyre::{Result, ensure, eyre};

use bg_movie_writer::BgMovieWriter;
use strand_cam_remote_control::RecordingConfig;
use strand_dynamic_frame::DynamicFrameOwned;

use crate::TimestampSource;

/// A frame's selected time and its provenance travel together.
pub(super) struct RecordingTimestamp {
    pub source: TimestampSource,
    pub time: jiff::Timestamp,
}

/// Snapshot the settings at the start command. Only the first frame (possibly
/// from the post-trigger buffer) tells us which clock to put in the MP4.
pub(super) enum Mp4Recording {
    Pending {
        config: Box<RecordingConfig>,
        queue_size: usize,
        path: PathBuf,
    },
    Active {
        writer: BgMovieWriter,
        source: TimestampSource,
    },
}

impl Mp4Recording {
    pub fn write(
        &mut self,
        frame: Arc<DynamicFrameOwned>,
        stamp: &RecordingTimestamp,
    ) -> Result<()> {
        match self {
            Self::Pending {
                config,
                queue_size,
                path,
            } => {
                let metadata = match config.as_mut() {
                    RecordingConfig::Mp4(cfg) => &mut cfg.h264_metadata,
                    RecordingConfig::Ffmpeg(cfg) => &mut cfg.h264_metadata,
                }
                .as_mut()
                .ok_or_else(|| eyre!("missing Strand Camera MP4 metadata"))?;
                metadata.timestamp_source = Some(stamp.source.clone().into());
                let mut writer =
                    BgMovieWriter::new(config.as_ref().clone(), *queue_size, path.clone());
                writer.write(frame, stamp.time)?;
                *self = Self::Active {
                    writer,
                    source: stamp.source.clone(),
                };
            }
            Self::Active { writer, source } => {
                ensure!(
                    *source == stamp.source,
                    "MP4 timestamp source changed from {source:?} to {:?} at {}",
                    stamp.source,
                    stamp.time
                );
                writer.write(frame, stamp.time)?;
            }
        }
        Ok(())
    }

    pub fn finish(self) -> Result<()> {
        if let Self::Active { mut writer, .. } = self {
            writer.finish()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use machine_vision_formats::PixFmt;

    use TimestampSource::{BraidTrigger, HostAcquiredTimestamp};
    use frame_source::FrameDataSource;
    use strand_cam_remote_control::{
        FfmpegRecordingConfig, H264Metadata, Mp4Codec, Mp4RecordingConfig,
    };

    fn built_in_config() -> RecordingConfig {
        RecordingConfig::Mp4(Mp4RecordingConfig {
            codec: Mp4Codec::H264LessAvc,
            max_framerate: Default::default(),
            h264_metadata: Some(H264Metadata::new("test", jiff::ZonedDateTime::now())),
        })
    }

    #[test]
    fn stopping_before_the_first_frame_creates_no_file() -> eyre::Result<()> {
        let dir = tempfile::tempdir()?;
        let recording = Mp4Recording::Pending {
            config: Box::new(built_in_config()),
            queue_size: 10,
            path: dir.path().join("test.mp4"),
        };
        recording.finish()?;
        assert_eq!(dir.path().read_dir()?.count(), 0);
        Ok(())
    }

    #[test]
    fn built_in_encoder_rejects_both_clock_changes() {
        check_stream_clock(built_in_config(), BraidTrigger, HostAcquiredTimestamp);
        check_stream_clock(built_in_config(), HostAcquiredTimestamp, BraidTrigger);
    }

    #[test]
    #[ignore = "requires ffmpeg with libx264"]
    fn ffmpeg_rejects_switch_to_braid_time() {
        let mut cfg = FfmpegRecordingConfig::default();
        cfg.codec_args.codec = Some("libx264".into());
        cfg.h264_metadata = Some(H264Metadata::new("test", jiff::ZonedDateTime::now()));
        check_stream_clock(
            RecordingConfig::Ffmpeg(cfg),
            HostAcquiredTimestamp,
            BraidTrigger,
        );
    }

    fn check_stream_clock(config: RecordingConfig, first: TimestampSource, other: TimestampSource) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.mp4");
        let mut recording = Mp4Recording::Pending {
            config: Box::new(config),
            queue_size: 10,
            path: path.clone(),
        };
        let frame = Arc::new(
            DynamicFrameOwned::from_buf(64, 64, 64, vec![0; 64 * 64], PixFmt::Mono8).unwrap(),
        );
        let start = jiff::Timestamp::now();
        for i in 0..3 {
            recording
                .write(
                    frame.clone(),
                    &RecordingTimestamp {
                        source: first.clone(),
                        time: start + jiff::SignedDuration::from_millis(i * 40),
                    },
                )
                .unwrap();
        }
        let stamp = RecordingTimestamp {
            source: other,
            time: start + jiff::SignedDuration::from_millis(120),
        };
        let error = recording.write(frame, &stamp).unwrap_err();
        assert!(
            error.to_string().contains("MP4 timestamp source changed"),
            "{error}"
        );

        // On error the frame processor drops the recording. The worker
        // should publish just the frames from the original clock.
        drop(recording);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !path.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "MP4 was never published"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut movie = frame_source::FrameSourceBuilder::new(&path)
            .do_decode_h264(false)
            .build_h264_in_mp4_source()
            .unwrap();
        assert_eq!(
            movie.h264_metadata.as_ref().unwrap().timestamp_source,
            Some(first.into())
        );
        assert_eq!(
            movie
                .decode_order_iter()
                .collect::<frame_source::Result<Vec<_>>>()
                .unwrap()
                .len(),
            3
        );
    }
}
