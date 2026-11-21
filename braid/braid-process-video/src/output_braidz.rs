// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use eyre::{self as anyhow, Result};
use std::collections::{BTreeMap, BTreeSet};

use braid_types::{PerCamSaveData, RawCamName};

use crate::{
    PerCamRenderFrame,
    config::{BraidRetrackVideoConfig, CameraCalibrationSource, TrackingParametersSource},
};

pub(crate) struct BraidStorage {
    pub(crate) cam_manager: flydra2::ConnectedCamerasManager,
    pub(crate) frame_data_tx: tokio::sync::mpsc::Sender<flydra2::StreamItem>,
    pub(crate) output_braidz_path: std::path::PathBuf,
    pub(crate) coord_proc_jh: tokio::task::JoinHandle<Result<()>>,
}

impl BraidStorage {
    pub(crate) async fn new(
        cfg: &BraidRetrackVideoConfig,
        b: &crate::config::BraidzOutputConfig,
        tracking_parameters: Option<braid_types::TrackingParams>,
        sources: &[crate::CameraSource],
        all_expected_cameras: BTreeSet<RawCamName>,
        expected_framerate: Option<f32>,
        braidz_calibration: Option<braidz_types::CalibrationInfo>,
    ) -> Result<Self> {
        let output_braidz_path = std::path::PathBuf::from(&b.filename);
        let output_dirname =
            if output_braidz_path.extension() == Some(std::ffi::OsStr::new("braidz")) {
                let mut output_dirname = output_braidz_path.clone();
                output_dirname.set_extension("braid"); // replace .braidz -> .braid
                output_dirname
            } else {
                anyhow::bail!("extension of braidz output file must be '.braidz'.");
            };
        // The directory is deleted again if processing fails, so it must be
        // ours alone: never one that was already there.
        if output_dirname.exists() {
            anyhow::bail!(
                "Path {} exists. The braidz output is assembled there, so it must not \
                 exist beforehand. If it is left over from an earlier run, remove it.",
                output_dirname.display()
            );
        }

        let recon = match cfg.processing_config.camera_calibration_source {
            CameraCalibrationSource::None => None,
            CameraCalibrationSource::CopyExisting => {
                let braidz_types::CalibrationInfo { water, cameras } = braidz_calibration.unwrap();
                Some(flydra_mvg::FlydraMultiCameraSystem::from_system(
                    cameras, water,
                ))
            }
        };

        let tracking_params: braid_types::TrackingParams = match cfg
            .processing_config
            .tracking_parameters_source
        {
            TrackingParametersSource::Default => match cfg.input_video.len() {
                1 => braid_types::default_tracking_params_flat_3d(),
                _ => braid_types::default_tracking_params_full_3d(),
            },
            TrackingParametersSource::CopyExisting => {
                if let Some(tracking_parameters) = tracking_parameters.as_ref() {
                    tracking_parameters.clone()
                } else {
                    anyhow::bail!(
                        "No tracking parameter source needed because braidz output is 'CopyExisting'."
                    );
                }
            }
        };

        let signal_all_cams_present =
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let signal_all_cams_synced = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));

        let braidz_per_cam_save_data: BTreeMap<RawCamName, PerCamSaveData> = sources
            .iter()
            .map(|source| {
                let raw_cam_name = source.per_cam_render.raw_name.clone();
                let current_image_png = source.per_cam_render.frame0_png_buf.clone();

                (
                    raw_cam_name,
                    PerCamSaveData {
                        current_image_png,
                        cam_settings_data: None,
                        feature_detect_settings: None,
                    },
                )
            })
            .collect();

        let mut cam_manager = flydra2::ConnectedCamerasManager::new(
            &recon,
            all_expected_cameras.clone(),
            signal_all_cams_present,
            signal_all_cams_synced,
            None,
            None,
        );

        for raw_cam_name in all_expected_cameras.iter() {
            let no_server = braid_types::BuiServerInfo::NoServer;
            cam_manager
                .register_new_camera(raw_cam_name, &no_server, None)
                .map_err(|msg| anyhow::anyhow!("Error registering new camera: {msg}"))?;
        }

        let (frame_data_tx, frame_data_rx) = tokio::sync::mpsc::channel(10);
        let frame_data_rx = tokio_stream::wrappers::ReceiverStream::new(frame_data_rx);
        let save_empty_data2d = true;
        let ignore_latency = true;
        let coord_processor = flydra2::CoordProcessor::new(
            flydra2::CoordProcessorConfig {
                tracking_params,
                save_empty_data2d,
                ignore_latency,
                mini_arena_debug_cfg: None,
                write_buffer_size_num_messages:
                    braid_config_data::default_write_buffer_size_num_messages(),
            },
            cam_manager.clone(),
            recon.clone(),
            flydra2::BraidMetadataBuilder::saving_program_name("braid-process-video"),
        )?;

        let save_cfg = flydra2::StartSavingCsvConfig {
            out_dir: output_dirname.to_path_buf(),
            local: None,
            local_time_zone: None,
            git_rev: "<impossible git rev>".into(),
            fps: expected_framerate,
            per_cam_data: braidz_per_cam_save_data,
            print_stats: true,
            save_performance_histograms: false,
            // This output is computed from existing videos and can be computed
            // again. If processing does not get to the end, see `close()`,
            // write no .braidz file: one cut short would look complete.
            if_interrupted: flydra2::IfSavingInterrupted::Delete,
        };

        coord_processor
            .braidz_write_tx
            .send(flydra2::SaveToDiskMsg::StartSavingCsv(save_cfg))
            .await
            .unwrap();

        let coord_proc_jh = tokio::spawn(async move {
            let coord_proc_fut = coord_processor.consume_stream(frame_data_rx, expected_framerate);
            coord_proc_fut.await?.await??;
            Ok(())
        });

        Ok(Self {
            cam_manager,
            frame_data_tx,
            output_braidz_path,
            coord_proc_jh,
        })
    }

    pub(crate) async fn render_frame(
        &mut self,
        out_fno: usize,
        synced_data: &crate::SyncedPictures,
        all_cam_render_data: &[PerCamRenderFrame<'_>],
    ) -> Result<()> {
        for cam_render_data in all_cam_render_data.iter() {
            let raw_cam_name = cam_render_data.p.raw_name.clone();
            let cam_num = self.cam_manager.cam_num(&raw_cam_name).unwrap();

            let trigger_timestamp = synced_data
                .braidz_info
                .as_ref()
                .and_then(|bi| bi.trigger_timestamp.clone());

            let frame_data = flydra2::FrameData::new(
                raw_cam_name,
                cam_num,
                braid_types::SyncFno(out_fno.try_into().unwrap()),
                trigger_timestamp,
                (&cam_render_data.pts_dt).into(),
                None,
                None,
            );

            let points: Vec<_> = cam_render_data
                .points
                .iter()
                .enumerate()
                .map(|(idx, xy)| {
                    let pt = braid_types::FlydraRawUdpPoint {
                        x0_abs: *xy.0,
                        y0_abs: *xy.1,
                        area: f64::NAN,
                        maybe_slope_eccentricty: None,
                        cur_val: 0,
                        mean_val: f64::NAN,
                        sumsqf_val: f64::NAN,
                    };
                    flydra2::NumberedRawUdpPoint {
                        idx: idx.try_into().unwrap(),
                        pt,
                    }
                })
                .collect();

            let fdp = flydra2::FrameDataAndPoints { frame_data, points };

            match self
                .frame_data_tx
                .send(flydra2::StreamItem::Packet(fdp))
                .await
            {
                Ok(()) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    pub(crate) async fn close(self) -> Result<()> {
        let BraidStorage {
            cam_manager: _,
            frame_data_tx,
            output_braidz_path: _,
            coord_proc_jh,
        } = self;

        // Announce the end of the stream. This is what tells the coord
        // processor, and through it the writer, that what was saved is
        // complete. A channel which merely closes, as it does when this is
        // dropped after an error instead of being closed, counts as an
        // interruption, and the writer then deletes the directory rather than
        // converting it to a .braidz file.
        let sent_eof = frame_data_tx.send(flydra2::StreamItem::EOF).await;

        // Stop transmitting frames, which causes coord processor to end.
        std::mem::drop(frame_data_tx);

        // Wait for coord processor to finish. If it has failed, that error
        // says more than the failure to send to it.
        coord_proc_jh.await??;
        sent_eof?;
        Ok(())
    }
}
