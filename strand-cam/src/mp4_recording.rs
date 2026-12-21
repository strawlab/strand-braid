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
