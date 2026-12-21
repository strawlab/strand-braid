// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use eyre::Result;
use ordered_float::NotNan;
use std::io::Write;

use crate::{PerCamRenderFrame, output_braidz::BraidStorage, output_video::VideoStorage};

pub(crate) enum OutputStorage<'lib, 'fonts> {
    Video(Box<VideoStorage<'lib, 'fonts>>),
    Debug(DebugStorage),
    Braid(BraidStorage),
}

impl<'lib, 'fonts> OutputStorage<'lib, 'fonts> {
    pub(crate) async fn render_frame(
        &mut self,
        out_fno: usize,
        synced_data: &crate::SyncedPictures,
        all_cam_render_data: &[PerCamRenderFrame<'_>],
        previous: &[Option<PerCamRenderFrame<'_>>],
    ) -> Result<()> {
        match self {
            OutputStorage::Debug(d) => {
                d.render_frame(out_fno, synced_data, all_cam_render_data)?;
            }
            OutputStorage::Braid(b) => {
                b.render_frame(out_fno, synced_data, all_cam_render_data)
                    .await?;
            }
            OutputStorage::Video(v) => {
                v.render_frame(out_fno, synced_data, all_cam_render_data, previous)
                    .await?;
            }
        }
        Ok(())
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        match self {
            OutputStorage::Debug(d) => &d.path,
            OutputStorage::Braid(b) => &b.output_braidz_path,
            OutputStorage::Video(v) => &v.path,
        }
    }

    pub(crate) async fn close(self) -> Result<()> {
        match self {
            OutputStorage::Debug(d) => d.close().await,
            OutputStorage::Braid(b) => b.close().await,
            OutputStorage::Video(v) => v.close().await,
        }
    }
}

pub(crate) struct DebugStorage {
    pub(crate) fd: std::fs::File,
    pub(crate) path: std::path::PathBuf,
    /// Moves the finished file to `path`; see [`Self::close`].
    pending: pending_file::PendingFile,
}

impl DebugStorage {
    /// Start a debug text file which appears at `path` once it is closed.
    pub(crate) fn new(path: &std::path::Path) -> Result<Self> {
        let (fd, pending) = pending_file::PendingFile::create(path)?;
        Ok(Self {
            fd,
            path: path.to_path_buf(),
            pending,
        })
    }

    pub(crate) fn render_frame(
        &mut self,
        out_fno: usize,
        synced_data: &crate::SyncedPictures,
        all_cam_render_data: &[PerCamRenderFrame<'_>],
    ) -> Result<()> {
        if let Some(braidz_info) = synced_data.braidz_info.as_ref() {
            if let Some(ts) = braidz_info.trigger_timestamp.as_ref() {
                let dt: jiff::Timestamp = ts.into();
                writeln!(
                    self.fd,
                    " - Output frame {}, Input frame {}, trigger timestamp {}",
                    out_fno, braidz_info.frame_num, dt
                )?;
            } else {
                writeln!(
                    self.fd,
                    " - Output frame {}, Input frame {}: Braidz present, but no trigger timestamp",
                    out_fno, braidz_info.frame_num,
                )?;
            }

            for kest_row in braidz_info.kalman_estimates.iter() {
                writeln!(self.fd, "  {kest_row:?}")?;
            }
        } else {
            writeln!(self.fd, " - Output frame {}: No braidz info", out_fno)?;
        }
        for cam_render_data in all_cam_render_data.iter() {
            let mut write_it = |pts: &[(NotNan<f64>, NotNan<f64>)], name| {
                if pts.is_empty() {
                    writeln!(
                        self.fd,
                        "   Output frame {}, camera {}: no detected {name} points",
                        out_fno, cam_render_data.p.best_name
                    )?;
                } else {
                    for xy in pts.iter() {
                        writeln!(
                            self.fd,
                            "   Output frame {}, camera {}: {name} points: {} {}",
                            out_fno, cam_render_data.p.best_name, xy.0, xy.1
                        )?;
                    }
                }
                Ok::<_, eyre::Error>(())
            };
            write_it(&cam_render_data.points, "feature")?;
            let pixels: Vec<_> = cam_render_data
                .reprojected_points
                .iter()
                .map(|p| p.xy)
                .collect();
            write_it(&pixels, "reprojected")?;
        }
        Ok(())
    }

    pub(crate) async fn close(self) -> Result<()> {
        let Self { fd, pending, .. } = self;
        drop(fd);
        pending.commit()?;
        Ok(())
    }
}
