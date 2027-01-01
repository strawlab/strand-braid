// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use libflate::{finish::AutoFinishUnchecked, gzip::Encoder};
use std::{io::Write, sync::Arc};
use tracing::info;

use braid_types::{
    BRAID_SCHEMA, CAM_SETTINGS_DIRNAME, CamInfoRow, FEATURE_DETECT_SETTINGS_DIRNAME,
    IMAGES_DIRNAME, MyFloat, RECONSTRUCT_LATENCY_HLOG_FNAME, REPROJECTION_DIST_HLOG_FNAME,
    TextlogRow, TrackingParams,
};

use braidz_types::BraidMetadata;

use crate::{
    ConnectedCamerasManager, ExperimentInfoRow, FrameDataAndPoints, HistogramWritingState,
    IfSavingInterrupted, KalmanEstimateRecord, OrderingWriter, Result, SaveToDiskMsg,
    StartSavingCsvConfig, TrackingParamsSaver, finish_histogram, histogram_record, save_hlog,
};

struct WritingState {
    output_dirname: std::path::PathBuf,
    /// What to do in `drop()` if `stopped` was never set.
    if_interrupted: IfSavingInterrupted,
    /// Set when saving was stopped on purpose, by `SaveToDiskMsg::StopSavingCsv`.
    stopped: bool,
    /// The readme file in the output directory.
    ///
    /// We keep this file open to establish locking on the open directory.
    ///
    /// In theory, we might prefer an open reference to the directory itself,
    /// but this does not seem possible. So we have a potential slight race
    /// condition when we have our directory but not yet the file handle on
    /// readme.
    readme_fd: Option<std::fs::File>,
    save_empty_data2d: bool,
    // kalman_estimates_wtr: Option<csv::Writer<Box<dyn std::io::Write>>>,
    kalman_estimates_wtr: Option<OrderingWriter>,
    data_assoc_wtr: Option<csv::Writer<Box<dyn std::io::Write + Send>>>,
    data_2d_wtr: csv::Writer<Box<dyn std::io::Write + Send>>,
    textlog_wtr: csv::Writer<Box<dyn std::io::Write + Send>>,
    trigger_clock_info_wtr: csv::Writer<Box<dyn std::io::Write + Send>>,
    experiment_info_wtr: csv::Writer<Box<dyn std::io::Write + Send>>,
    writer_stats: Option<(usize, usize)>,
    file_start_time: std::time::SystemTime,

    reconstruction_latency_usec: Option<HistogramWritingState>,
    reproj_dist_pixels: Option<HistogramWritingState>,
    last_flush: std::time::Instant,
}

fn _test_writing_state_is_send() {
    // Compile-time test to ensure WritingState implements Send trait.
    fn implements<T: Send>() {}
    implements::<WritingState>();
}

#[derive(Clone, Debug)]
pub enum BraidMetadataBuilder {
    GenerateNew(MetadataParts),
    Existing(BraidMetadata),
}

impl BraidMetadataBuilder {
    /// Constructor to help with backwards compatibility
    pub fn saving_program_name<S: Into<String>>(saving_program_name: S) -> BraidMetadataBuilder {
        BraidMetadataBuilder::GenerateNew(MetadataParts {
            saving_program_name: saving_program_name.into(),
            ptp_utc_offset_secs: None,
        })
    }

    /// Record how many seconds PTP time was taken to be ahead of UTC (see
    /// [BraidMetadata::ptp_utc_offset_secs]).
    pub fn ptp_utc_offset_secs(self, ptp_utc_offset_secs: Option<i32>) -> BraidMetadataBuilder {
        match self {
            BraidMetadataBuilder::GenerateNew(parts) => {
                BraidMetadataBuilder::GenerateNew(MetadataParts {
                    ptp_utc_offset_secs,
                    ..parts
                })
            }
            BraidMetadataBuilder::Existing(metadata) => {
                BraidMetadataBuilder::Existing(BraidMetadata {
                    ptp_utc_offset_secs,
                    ..metadata
                })
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct MetadataParts {
    saving_program_name: String,
    ptp_utc_offset_secs: Option<i32>,
}

impl WritingState {
    fn new(
        cfg: StartSavingCsvConfig,
        cam_info_rows: Vec<CamInfoRow>,
        recon: &Option<flydra_mvg::FlydraMultiCameraSystem<MyFloat>>,
        tracking_params: Arc<TrackingParams>,
        save_empty_data2d: bool,
        metadata_builder: BraidMetadataBuilder,
    ) -> Result<Self> {
        let output_dirname = cfg.out_dir;
        let if_interrupted = cfg.if_interrupted;
        let local = cfg.local;
        let local_time_zone = cfg.local_time_zone;
        let git_revision = cfg.git_rev;
        let fps = cfg.fps;
        let per_cam_data = cfg.per_cam_data;

        // Backward-incompatible changes to what is saved require a BRAID_SCHEMA bump (see its definition).

        // create output dir
        std::fs::create_dir_all(&output_dirname)?;

        // Until we obtain the readme file handle, we have a small race
        // condition where another process could also open this directory.

        let readme_fd = {
            let readme_path = output_dirname.join(braid_types::README_MD_FNAME);

            let mut fd = std::fs::File::create(readme_path)?;

            // Start and end it with some newlines so the text is more
            // readable.
            fd.write_all(
                "\n\nThis is data saved by the braid program. \
                See https://strawlab.org/braid for more information.\n\n"
                    .as_bytes(),
            )
            .unwrap();
            Some(fd)
        };

        {
            let braid_metadata_path = output_dirname.join(braid_types::BRAID_METADATA_YML_FNAME);

            let metadata = match metadata_builder {
                BraidMetadataBuilder::GenerateNew(parts) => {
                    BraidMetadata {
                        schema: BRAID_SCHEMA, // BraidMetadataSchemaTag
                        git_revision: git_revision.clone(),
                        original_recording_time: local.clone(),
                        original_recording_time_zone: local_time_zone.clone(),
                        save_empty_data2d,
                        saving_program_name: parts.saving_program_name,
                        saving_time: Some(jiff::Timestamp::now()),
                        ptp_utc_offset_secs: parts.ptp_utc_offset_secs,
                    }
                }
                BraidMetadataBuilder::Existing(metadata) => metadata,
            };
            let metadata_buf = strand_yaml::to_string(&metadata).unwrap();

            let mut fd = std::fs::File::create(braid_metadata_path)?;
            fd.write_all(metadata_buf.as_bytes()).unwrap();
        }

        // write images
        {
            let mut image_path = output_dirname.clone();
            image_path.push(IMAGES_DIRNAME);
            std::fs::create_dir_all(&image_path)?;

            for (raw_cam_name, data) in per_cam_data.iter() {
                let buf = data.current_image_png.as_slice();
                let fname = format!("{}.png", raw_cam_name.as_str());
                let fullpath = image_path.clone().join(fname);
                let mut fd = std::fs::File::create(&fullpath)?;
                fd.write_all(buf)?;
            }
        }

        // write camera settings
        {
            let mut cam_settings_path = output_dirname.clone();
            cam_settings_path.push(CAM_SETTINGS_DIRNAME);
            if per_cam_data
                .iter()
                .any(|(_, x)| x.cam_settings_data.is_some())
            {
                std::fs::create_dir_all(&cam_settings_path)?;
            }

            for (raw_cam_name, cam) in per_cam_data.iter() {
                if let Some(data) = &cam.cam_settings_data {
                    let fname = format!(
                        "{}.{}",
                        raw_cam_name.as_str(),
                        data.current_cam_settings_extension
                    );
                    let fullpath = cam_settings_path.clone().join(fname);
                    let mut fd = std::fs::File::create(&fullpath)?;
                    fd.write_all(data.current_cam_settings_buf.as_bytes())?;
                }
            }
        }

        // write feature detection settings
        {
            let mut feature_detect_settings_path = output_dirname.clone();
            feature_detect_settings_path.push(FEATURE_DETECT_SETTINGS_DIRNAME);
            if per_cam_data
                .iter()
                .any(|(_, x)| x.feature_detect_settings.is_some())
            {
                std::fs::create_dir_all(&feature_detect_settings_path)?;
            }

            for (raw_cam_name, cam) in per_cam_data.iter() {
                if let Some(data) = &cam.feature_detect_settings {
                    let buf = toml::to_string(&data.current_feature_detect_settings)?;
                    let fname = format!("{}.toml", raw_cam_name.as_str());
                    let fullpath = feature_detect_settings_path.join(fname);
                    let mut fd = std::fs::File::create(&fullpath)?;
                    fd.write_all(buf.as_bytes())?;
                }
            }
        }

        // write cam info (pairs of CamNum and cam name)
        {
            let mut csv_path = output_dirname.clone();
            csv_path.push(format!("{}.gz", braid_types::CAM_INFO_CSV_FNAME));
            let fd = std::fs::File::create(&csv_path)?;
            let fd: Box<dyn std::io::Write + Send> =
                Box::new(AutoFinishUnchecked::new(Encoder::new(fd)?));
            let mut cam_info_wtr = csv::Writer::from_writer(fd);
            for row in cam_info_rows.iter() {
                cam_info_wtr.serialize(row)?;
            }
        }

        // write calibration
        if let Some(recon) = recon {
            let mut cal_path = output_dirname.clone();
            cal_path.push(braid_types::CALIBRATION_XML_FNAME);
            let fd = std::fs::File::create(&cal_path)?;
            recon.to_flydra_xml(fd)?;
        }

        // open textlog and write initial message
        let textlog_wtr = {
            // The first message is about the recording. A file made later
            // from a recording, e.g. by retracking, is given the time and
            // time zone of that recording here, as in its metadata, and not
            // those of the computer it is made on.
            let (local_datetime, local_time_zone) = match &local {
                Some(local) => (local.clone(), local_time_zone.clone()),
                None => {
                    let now = jiff::ZonedDateTime::now();
                    let time_zone = strand_datetime_conversion::iana_time_zone_name(&now);
                    (now, time_zone)
                }
            };
            let mainbrain_timestamp = strand_datetime_conversion::datetime_to_f64(&local_datetime);
            let (tzname_str, tzname) = match local_time_zone {
                Some(tzname) => ("time_tzname0", tzname),
                None => {
                    tracing::debug!("Time zone name not known, using UTC offset instead.");
                    let offset_secs = local_datetime.offset().seconds();
                    ("UTC_offset_secs", format!("{offset_secs}"))
                }
            };

            let fps = match fps {
                Some(fps) => format!("{fps}"),
                None => "unknown".to_string(),
            };
            let version = "2.0.0";
            let message = format!(
                "MainBrain running at {fps} fps, (\
                flydra_version {version}, git_revision {git_revision}, {tzname_str} {tzname})",
            );

            let tps = TrackingParamsSaver {
                tracking_params: (*tracking_params).clone(),
                git_revision,
            };
            let message2 = serde_json::to_string(&tps)?;

            let textlog: Vec<TextlogRow> = vec![
                TextlogRow {
                    mainbrain_timestamp,
                    cam_id: "mainbrain".to_string(),
                    host_timestamp: mainbrain_timestamp,
                    message,
                },
                TextlogRow {
                    mainbrain_timestamp,
                    cam_id: "mainbrain".to_string(),
                    host_timestamp: mainbrain_timestamp,
                    message: message2,
                },
            ];

            // We do not stream this to .gz because we want to maximize chances
            // that it is completely flushed to disk even in event of a panic.
            let mut csv_path = output_dirname.clone();
            csv_path.push(braid_types::TEXTLOG_CSV_FNAME);
            let fd = std::fs::File::create(&csv_path)?;
            let mut textlog_wtr =
                csv::Writer::from_writer(Box::new(fd) as Box<dyn std::io::Write + Send>);
            for row in textlog.iter() {
                textlog_wtr.serialize(row)?;
            }
            // Flush to disk. In case braid crashes, at least we want to recover this info.
            textlog_wtr.flush()?;
            textlog_wtr
        };

        // kalman estimates
        let kalman_estimates_wtr = if let Some(_recon) = recon {
            let mut csv_path = output_dirname.clone();
            csv_path.push(format!("{}.gz", braid_types::KALMAN_ESTIMATES_CSV_FNAME));
            let fd = std::fs::File::create(&csv_path)?;
            let fd: Box<dyn std::io::Write + Send> =
                Box::new(AutoFinishUnchecked::new(Encoder::new(fd)?));
            Some(OrderingWriter::new(csv::Writer::from_writer(fd)))
        } else {
            None
        };

        let trigger_clock_info_wtr = {
            let mut csv_path = output_dirname.clone();
            csv_path.push(format!("{}.gz", braid_types::TRIGGER_CLOCK_INFO_CSV_FNAME));
            let fd = std::fs::File::create(&csv_path)?;
            let fd: Box<dyn std::io::Write + Send> =
                Box::new(AutoFinishUnchecked::new(Encoder::new(fd)?));
            csv::Writer::from_writer(fd)
        };

        let experiment_info_wtr = {
            // We do not stream this to .gz because we want to maximize chances
            // that it is completely flushed to disk even in event of a panic.
            let mut csv_path = output_dirname.clone();
            csv_path.push(braid_types::EXPERIMENT_INFO_CSV_FNAME);
            let fd = std::fs::File::create(&csv_path)?;
            csv::Writer::from_writer(Box::new(fd) as Box<dyn std::io::Write + Send>)
        };

        let data_assoc_wtr = if let Some(_recon) = recon {
            let mut csv_path = output_dirname.clone();
            csv_path.push(format!("{}.gz", braid_types::DATA_ASSOCIATE_CSV_FNAME));
            let fd = std::fs::File::create(&csv_path)?;
            let fd: Box<dyn std::io::Write + Send> =
                Box::new(AutoFinishUnchecked::new(Encoder::new(fd)?));
            Some(csv::Writer::from_writer(fd))
        } else {
            None
        };

        let data_2d_wtr = {
            let mut csv_path = output_dirname.clone();
            csv_path.push(format!("{}.gz", braid_types::DATA2D_DISTORTED_CSV_FNAME));
            let fd = std::fs::File::create(&csv_path)?;
            let fd: Box<dyn std::io::Write + Send> =
                Box::new(AutoFinishUnchecked::new(Encoder::new(fd)?));
            csv::Writer::from_writer(fd)
        };

        let writer_stats = if cfg.print_stats { Some((0, 0)) } else { None };

        let file_start_time = if let Some(local) = local {
            strand_datetime_conversion::to_system_time(&local)
        } else {
            std::time::SystemTime::now()
        };

        let (reconstruction_latency_usec, reproj_dist_pixels) = if cfg.save_performance_histograms {
            (
                Some(HistogramWritingState::default()),
                Some(HistogramWritingState::default()),
            )
        } else {
            (None, None)
        };

        Ok(Self {
            output_dirname,
            if_interrupted,
            stopped: false,
            readme_fd,
            save_empty_data2d,
            kalman_estimates_wtr,
            data_assoc_wtr,
            data_2d_wtr,
            textlog_wtr,
            trigger_clock_info_wtr,
            experiment_info_wtr,
            writer_stats,
            file_start_time,
            reconstruction_latency_usec,
            reproj_dist_pixels,
            last_flush: std::time::Instant::now(),
        })
    }

    fn save_data_2d_distorted(&mut self, fdp: FrameDataAndPoints) -> Result<usize> {
        let data2d_distorted = fdp.into_save(self.save_empty_data2d);
        for row in data2d_distorted.iter() {
            self.data_2d_wtr.serialize(row)?;
        }
        Ok(data2d_distorted.len())
    }

    fn flush_all(&mut self) -> Result<()> {
        if let Some(ref mut kew) = self.kalman_estimates_wtr {
            kew.flush()?;
        }
        if let Some(ref mut daw) = self.data_assoc_wtr {
            daw.flush()?;
        }
        self.data_2d_wtr.flush()?;
        self.textlog_wtr.flush()?;
        self.trigger_clock_info_wtr.flush()?;
        self.experiment_info_wtr.flush()?;
        self.last_flush = std::time::Instant::now();
        Ok(())
    }
}

impl Drop for WritingState {
    fn drop(&mut self) {
        tracing::debug!("WritingState is being dropped, flushing all data to disk.");
        fn dummy_csv() -> csv::Writer<Box<dyn std::io::Write + Send>> {
            let fd = Box::new(Vec::with_capacity(0));
            csv::Writer::from_writer(fd)
        }

        if let Some(count) = self.writer_stats {
            info!(
                "    {} rows of 2d detections, {} rows of kalman estimates",
                count.0, count.1
            );
        }

        // Drop all CSV files, which closes them.
        {
            self.kalman_estimates_wtr.take();
            self.data_assoc_wtr.take();
            // Could equivalently call `.flush()` on the writers?
            self.data_2d_wtr = dummy_csv();
            self.textlog_wtr = dummy_csv();
            self.trigger_clock_info_wtr = dummy_csv();
            self.experiment_info_wtr = dummy_csv();
        }

        // Move out original output name so that a subsequent call to `drop()`
        // doesn't accidentally overwrite our real data.
        let output_dirname = std::mem::take(&mut self.output_dirname);

        let now_system = std::time::SystemTime::now();
        {
            if let Some(reconstruction_latency_usec) = &mut self.reconstruction_latency_usec {
                finish_histogram(
                    &mut reconstruction_latency_usec.current_store,
                    self.file_start_time,
                    &mut reconstruction_latency_usec.histograms,
                    now_system,
                )
                .unwrap();

                save_hlog(
                    &output_dirname,
                    RECONSTRUCT_LATENCY_HLOG_FNAME,
                    &reconstruction_latency_usec.histograms,
                    self.file_start_time,
                );
            }

            if let Some(reproj_dist_pixels) = &mut self.reproj_dist_pixels {
                finish_histogram(
                    &mut reproj_dist_pixels.current_store,
                    self.file_start_time,
                    &mut reproj_dist_pixels.histograms,
                    now_system,
                )
                .unwrap();

                save_hlog(
                    &output_dirname,
                    REPROJECTION_DIST_HLOG_FNAME,
                    &reproj_dist_pixels.histograms,
                    self.file_start_time,
                );
            }
        }

        if !self.stopped {
            // Saving was not stopped on purpose: the sender went away or this
            // writer failed. What is in the directory may be incomplete.
            match self.if_interrupted {
                IfSavingInterrupted::SaveBraidz => {}
                IfSavingInterrupted::Delete => {
                    tracing::warn!(
                        "Saving to {} was interrupted. Deleting it and writing no .braidz file.",
                        output_dirname.display()
                    );
                    self.readme_fd = None;
                    if let Err(err) = std::fs::remove_dir_all(&output_dirname) {
                        tracing::error!(
                            "Error removing directory {}: {err}",
                            output_dirname.display()
                        );
                    }
                    return;
                }
                IfSavingInterrupted::KeepDir => {
                    tracing::warn!(
                        "Saving to {} was interrupted. Keeping it for inspection and writing \
                         no .braidz file.",
                        output_dirname.display()
                    );
                    self.readme_fd = None;
                    return;
                }
            }
        }

        // Compress the saved directory into a .braidz file.
        {
            // TODO: read all the (forward) kalman estimates and smooth them to
            // an additional file. If we do it here, it is done after the
            // realtime tracking and thus does not interfere with recording
            // data. On the other hand, if we smooth at the end of each
            // trajectory, those smoothing costs are amortized throughout the
            // experiment.

            let replace_extension = match output_dirname.extension() {
                Some(ext) => ext == "braid",
                None => false,
            };

            // compute the name of the zip file.
            let output_zipfile: std::path::PathBuf = if replace_extension {
                output_dirname.with_extension("braidz")
            } else {
                let mut tmp = output_dirname.clone().into_os_string();
                tmp.push(".braidz");
                tmp.into()
            };

            info!("creating zip file {}", output_zipfile.display());
            braidz_writer::dir_to_braidz(&output_dirname, output_zipfile).unwrap();

            // Release the file so we no longer have exclusive access to the
            // directory. (Until we remove the directory, we have a small race
            // condition where another process could open the directory without
            // obtaining the readme file handle.)
            self.readme_fd = None;

            // Once the original directory is written successfully to a zip
            // file, we remove it.
            info!(
                "done creating zip file, removing {}",
                output_dirname.display()
            );
            match std::fs::remove_dir_all(&output_dirname) {
                Ok(()) => {}
                Err(err) => {
                    panic!(
                        "Error removing original directory {}: {}",
                        output_dirname.display(),
                        err
                    );
                }
            }
        }
        tracing::debug!("Done writing braidz data to disk.");
    }
}

/// Listen to a Receiver for messages and save the data to disk.
///
/// This function only exits upon error or when the Sender counterpart to the
/// Receiver has closed. It blocks and does not use an async context and thus
/// should be spawned with `tokio::task::spawn_blocking`.
#[tracing::instrument(level = "debug", skip_all)]
pub(crate) fn writer_task_main(
    mut braidz_write_rx: tokio::sync::mpsc::Receiver<SaveToDiskMsg>,
    cam_manager: ConnectedCamerasManager,
    recon: Option<flydra_mvg::FlydraMultiCameraSystem<MyFloat>>,
    tracking_params: Arc<TrackingParams>,
    save_empty_data2d: bool,
    metadata_builder: BraidMetadataBuilder,
    ignore_latency: bool,
) -> Result<()> {
    use crate::SaveToDiskMsg::*;
    use std::time::Duration;

    let mut writing_state: Option<WritingState> = None;

    const FLUSH_INTERVAL: u64 = 1;
    let flush_interval = Duration::from_secs(FLUSH_INTERVAL);

    tracing::debug!("Starting braidz writer task.");

    while let Some(msg) = braidz_write_rx.blocking_recv() {
        // TODO: improve flushing. Specifically, if we block for a long time
        // without receiving a message here, we will not flush to disk. To do
        // that, though, we would have a timeout on `blocking_recv`, which
        // doesn't seem possible.
        match msg {
            KalmanEstimate(ke) => {
                let KalmanEstimateRecord {
                    record,
                    data_assoc_rows,
                    mean_reproj_dist_100x,
                    production_timestamp,
                } = ke;
                let trigger_timestamp = record.timestamp.clone();

                // Now actually send the data to the writers.
                if let Some(ref mut ws) = writing_state {
                    if let Some(ref mut kew) = ws.kalman_estimates_wtr {
                        kew.serialize(record)?;
                        if let Some(count) = ws.writer_stats.as_mut() {
                            count.1 += 1
                        }
                    }
                    if let Some(ref mut daw) = ws.data_assoc_wtr {
                        for row in data_assoc_rows.iter() {
                            daw.serialize(row)?;
                        }
                    }

                    if !ignore_latency {
                        // Log reconstruction latency to histogram. The latency
                        // is measured from frame acquisition to when the
                        // tracker produced the estimate (NOT to now: this
                        // writer dequeues rows behind a channel and a periodic
                        // flush, and that delay is not tracking latency).
                        if let (Some(trigger_timestamp), Some(produced_at)) =
                            (trigger_timestamp, production_timestamp)
                        {
                            // `trigger_timestamp` is when this frame was acquired.
                            // It may be None if it cannot be inferred while the
                            // triggerbox clock model is first initializing.
                            let then: jiff::Timestamp = trigger_timestamp.into();
                            let elapsed = produced_at.duration_since(then);
                            let now_system =
                                strand_datetime_conversion::to_system_time(&produced_at);

                            let latency_usec = elapsed.as_micros();
                            if latency_usec >= 0
                                && let Some(reconstruction_latency_usec) =
                                    &mut ws.reconstruction_latency_usec
                            {
                                // The latency should always be positive, but as_micros()
                                // can return negative and we don't want to panic if time goes
                                // backwards for some reason.
                                match histogram_record(
                                    latency_usec as u64,
                                    &mut reconstruction_latency_usec.current_store,
                                    1000 * 1000 * 60,
                                    2,
                                    ws.file_start_time,
                                    &mut reconstruction_latency_usec.histograms,
                                    now_system,
                                ) {
                                    Ok(()) => {}
                                    Err(_) => tracing::error!(
                                        "latency value {} out of expected range",
                                        latency_usec
                                    ),
                                }
                            }
                        }
                    }

                    {
                        if let Some(mean_reproj_dist_100x) = mean_reproj_dist_100x {
                            let now_system = std::time::SystemTime::now();

                            if let Some(reproj_dist_pixels) = &mut ws.reproj_dist_pixels {
                                match histogram_record(
                                    mean_reproj_dist_100x,
                                    &mut reproj_dist_pixels.current_store,
                                    1000000,
                                    2,
                                    ws.file_start_time,
                                    &mut reproj_dist_pixels.histograms,
                                    now_system,
                                ) {
                                    Ok(()) => {}
                                    Err(_) => tracing::error!(
                                        "mean reprojection 100x distance value {} out of expected range",
                                        mean_reproj_dist_100x
                                    ),
                                }
                            }
                        }
                    }
                }

                // simply drop data if no file opened
            }
            Data2dDistorted(fdp) => {
                if let Some(ref mut ws) = writing_state {
                    let rows = ws.save_data_2d_distorted(fdp)?;
                    if let Some(count) = ws.writer_stats.as_mut() {
                        count.0 += rows;
                    }
                }
                // simply drop data if no file opened
            }
            StartSavingCsv(cfg) => {
                let out_dir = cfg.out_dir.clone();
                let if_interrupted = cfg.if_interrupted;
                match WritingState::new(
                    cfg,
                    cam_manager.sample(),
                    &recon,
                    tracking_params.clone(),
                    save_empty_data2d,
                    metadata_builder.clone(),
                ) {
                    Ok(ws) => writing_state = Some(ws),
                    Err(err) => {
                        // No `WritingState` exists to clean up a directory
                        // which was only partly set up.
                        if if_interrupted == IfSavingInterrupted::Delete {
                            let _ = std::fs::remove_dir_all(&out_dir);
                        }
                        return Err(err);
                    }
                }
            }
            StopSavingCsv => {
                // Saving ends on purpose, so what was saved is complete.
                if let Some(ws) = writing_state.as_mut() {
                    ws.stopped = true;
                }
                // This will drop `writing_state`, and thus the writers, and
                // thus close them.
                writing_state = None;
            }
            SetExperimentUuid(uuid) => {
                let entry = ExperimentInfoRow { uuid };
                if let Some(ref mut ws) = writing_state {
                    ws.experiment_info_wtr.serialize(&entry)?;
                }
            }
            Textlog(entry) => {
                if let Some(ref mut ws) = writing_state {
                    ws.textlog_wtr.serialize(&entry)?;
                }
                // simply drop data if no file opened
            }
            TriggerClockInfo(entry) => {
                if let Some(ref mut ws) = writing_state {
                    ws.trigger_clock_info_wtr.serialize(&entry)?;
                }
                // simply drop data if no file opened
            }
        }

        if let Some(ref mut ws) = writing_state
            && ws.last_flush.elapsed() > flush_interval
        {
            ws.flush_all()?;
        }
    }
    tracing::info!("Done with braidz writer task.");
    Ok(())
}

#[cfg(test)]
mod test {
    use super::*;
    use eyre::WrapErr;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn ptp_utc_offset_is_recorded_only_when_known() -> eyre::Result<()> {
        let metadata = |builder: BraidMetadataBuilder| {
            let BraidMetadataBuilder::GenerateNew(parts) = builder else {
                panic!("expected GenerateNew");
            };
            BraidMetadata {
                schema: BRAID_SCHEMA,
                git_revision: "".into(),
                original_recording_time: None,
                original_recording_time_zone: None,
                save_empty_data2d: false,
                saving_program_name: parts.saving_program_name,
                saving_time: None,
                ptp_utc_offset_secs: parts.ptp_utc_offset_secs,
            }
        };
        let tai =
            metadata(BraidMetadataBuilder::saving_program_name("t").ptp_utc_offset_secs(Some(37)));
        let tai_yaml = strand_yaml::to_string(&tai)?;
        assert!(tai_yaml.contains("ptp_utc_offset_secs: 37"), "{tai_yaml}");
        let reread: BraidMetadata = strand_yaml::from_str(&tai_yaml)?;
        assert_eq!(reread.ptp_utc_offset_secs, Some(37));

        let no_ptp = metadata(BraidMetadataBuilder::saving_program_name("t"));
        let no_ptp_yaml = strand_yaml::to_string(&no_ptp)?;
        assert!(
            !no_ptp_yaml.contains("ptp_utc_offset_secs"),
            "{no_ptp_yaml}"
        );
        let reread: BraidMetadata = strand_yaml::from_str(&no_ptp_yaml)?;
        assert_eq!(reread.ptp_utc_offset_secs, None);
        Ok(())
    }

    /// Build a `WritingState` whose single camera reports `cfg` as its feature
    /// detection settings, let it write, and return the contents of the
    /// per-camera file it saved under `feature_detect_settings/`.
    fn write_and_read_feature_detect_settings(
        cfg: flydra_feature_detector_types::ImPtDetectCfg,
    ) -> eyre::Result<String> {
        let root = tempfile::tempdir()?;
        let braid_root = root.path().join("test.braid");

        let raw_cam_name = braid_types::RawCamName::new("Basler-1234".to_string());
        let mut per_cam_data = std::collections::BTreeMap::new();
        per_cam_data.insert(
            raw_cam_name.clone(),
            braid_types::PerCamSaveData {
                current_image_png: Vec::new().into(),
                cam_settings_data: None,
                feature_detect_settings: Some(braid_types::UpdateFeatureDetectSettings {
                    current_feature_detect_settings: cfg,
                }),
            },
        );

        let start_cfg = StartSavingCsvConfig {
            out_dir: braid_root.clone(),
            local: None,
            local_time_zone: None,
            git_rev: "<test>".into(),
            fps: None,
            per_cam_data,
            print_stats: false,
            save_performance_histograms: false,
            if_interrupted: Default::default(),
        };
        let cam_manager = ConnectedCamerasManager::new(
            &None,
            std::collections::BTreeSet::new(),
            Arc::new(AtomicBool::new(true)),
            Arc::new(AtomicBool::new(true)),
            None,
            None,
        );

        // Held alive: dropping a `WritingState` zips the directory into a
        // .braidz and removes it, taking the file we want to inspect with it.
        let ws = WritingState::new(
            start_cfg,
            cam_manager.sample(),
            &None,
            Arc::new(braid_types::default_tracking_params_full_3d()),
            true,
            BraidMetadataBuilder::saving_program_name(format!("{}:{}", file!(), line!())),
        )?;

        let saved = braid_root
            .join(FEATURE_DETECT_SETTINGS_DIRNAME)
            .join(format!("{}.toml", raw_cam_name.as_str()));
        let buf = std::fs::read_to_string(&saved)
            .wrap_err_with(|| format!("reading {}", saved.display()))?;
        std::mem::drop(ws);
        Ok(buf)
    }

    /// Start saving a recording which started at `local` in the time zone
    /// `local_time_zone` and return the contents of `braid_metadata.yml` and
    /// the first message in `textlog.csv`.
    fn metadata_and_first_textlog_row(
        local: Option<jiff::ZonedDateTime>,
        local_time_zone: Option<String>,
    ) -> eyre::Result<(String, TextlogRow)> {
        let root = tempfile::tempdir()?;
        let braid_root = root.path().join("test.braid");

        let start_cfg = StartSavingCsvConfig {
            out_dir: braid_root.clone(),
            local,
            local_time_zone,
            git_rev: "<test>".into(),
            fps: None,
            per_cam_data: Default::default(),
            print_stats: false,
            save_performance_histograms: false,
            if_interrupted: Default::default(),
        };
        let cam_manager = ConnectedCamerasManager::new(
            &None,
            std::collections::BTreeSet::new(),
            Arc::new(AtomicBool::new(true)),
            Arc::new(AtomicBool::new(true)),
            None,
            None,
        );

        // Held alive: dropping a `WritingState` zips the directory into a
        // .braidz and removes it, taking the files we want to inspect with it.
        let ws = WritingState::new(
            start_cfg,
            cam_manager.sample(),
            &None,
            Arc::new(braid_types::default_tracking_params_full_3d()),
            true,
            BraidMetadataBuilder::saving_program_name("t"),
        )?;

        let read = |fname: &str| {
            let path = braid_root.join(fname);
            std::fs::read_to_string(&path).wrap_err_with(|| format!("reading {}", path.display()))
        };
        let metadata = read(braid_types::BRAID_METADATA_YML_FNAME)?;
        let textlog = read(braid_types::TEXTLOG_CSV_FNAME)?;
        std::mem::drop(ws);

        let row0 = csv::Reader::from_reader(textlog.as_bytes())
            .into_deserialize()
            .next()
            .ok_or_else(|| eyre::eyre!("empty textlog.csv"))??;
        Ok((metadata, row0))
    }

    /// A time in a time zone which is neither that of a developer's computer
    /// nor UTC as on a CI runner, to tell it from the time zone of the
    /// computer running the test.
    fn johannesburg_recording_time() -> eyre::Result<jiff::ZonedDateTime> {
        let ts: jiff::Timestamp = "2026-06-25T15:16:03.339709124Z".parse()?;
        Ok(ts.to_zoned_datetime(jiff::tz::TimeZone::get("Africa/Johannesburg")?))
    }

    /// The metadata has the recording time with its UTC offset, as plain RFC
    /// 3339, and beside it the name of the time zone. The first message of the
    /// textlog is for that time and time zone too. This holds whether the
    /// recording starts now (Braid) or was made earlier and elsewhere
    /// (retracking, which passes on what the original file has).
    #[test]
    fn recording_time_zone_is_saved() -> eyre::Result<()> {
        let local = johannesburg_recording_time()?;
        let (metadata, row0) = metadata_and_first_textlog_row(
            Some(strand_datetime_conversion::fixed_offset(&local)),
            strand_datetime_conversion::iana_time_zone_name(&local),
        )?;

        assert!(
            metadata.contains(
                "original_recording_time: 2026-06-25T17:16:03.339709124+02:00\n\
                 original_recording_time_zone: Africa/Johannesburg\n"
            ),
            "{metadata}"
        );

        assert_eq!(
            strand_datetime_conversion::f64_to_datetime(row0.mainbrain_timestamp)
                .duration_since(local.timestamp())
                .abs()
                .as_millis(),
            0
        );
        assert!(
            row0.message
                .ends_with(", time_tzname0 Africa/Johannesburg)"),
            "{}",
            row0.message
        );
        Ok(())
    }

    /// When the file is written is saved apart from when the recording was
    /// made, which for a retracked file is long before.
    #[test]
    fn saving_time_is_now_whatever_the_recording_time() -> eyre::Result<()> {
        let recording_time = johannesburg_recording_time()?;
        let before = jiff::Timestamp::now();
        let (metadata, _) = metadata_and_first_textlog_row(
            Some(strand_datetime_conversion::fixed_offset(&recording_time)),
            None,
        )?;
        let after = jiff::Timestamp::now();

        let metadata: BraidMetadata = strand_yaml::from_str(&metadata)?;
        let saving_time = metadata.saving_time.unwrap();
        assert!(before <= saving_time && saving_time <= after);
        assert_eq!(
            metadata.original_recording_time.unwrap().timestamp(),
            recording_time.timestamp()
        );
        Ok(())
    }

    /// Where the time zone of the recording is not known by name, none is
    /// saved: not that of the computer writing the file either.
    #[test]
    fn unnamed_recording_time_zone_is_saved_as_utc_offset() -> eyre::Result<()> {
        let local = strand_datetime_conversion::fixed_offset(&johannesburg_recording_time()?);
        let (metadata, row0) = metadata_and_first_textlog_row(Some(local), None)?;

        assert!(
            metadata.contains("original_recording_time: 2026-06-25T17:16:03.339709124+02:00\n"),
            "{metadata}"
        );
        assert!(
            !metadata.contains("original_recording_time_zone"),
            "{metadata}"
        );
        assert!(
            row0.message.ends_with(", UTC_offset_secs 7200)"),
            "{}",
            row0.message
        );
        Ok(())
    }

    /// The saved file must name every parameter, even the ones the user left at
    /// their default, so a `.braidz` is a complete record of how its 2D data
    /// was produced. This is what stops a future `skip_serializing_if` (or a
    /// scheme that saved the user's config text verbatim) from quietly
    /// dropping that provenance now that omitted fields are allowed on input.
    #[test]
    fn feature_detect_settings_records_every_parameter() -> eyre::Result<()> {
        let buf = write_and_read_feature_detect_settings(Default::default())?;
        for field in [
            "do_update_background_model",
            "polarity",
            "alpha",
            "n_sigma",
            "bright_non_gaussian_cutoff",
            "bright_non_gaussian_replacement",
            "bg_update_interval",
            "diff_threshold",
            "use_cmp",
            "max_num_points",
            "feature_window_size",
            "clear_fraction",
            "despeckle_threshold",
            "valid_region",
        ] {
            assert!(
                buf.contains(field),
                "{field} missing from saved settings:\n{buf}"
            );
        }
        // and it must read back as exactly what was in use
        let readback: flydra_feature_detector_types::ImPtDetectCfg = toml::from_str(&buf)?;
        assert_eq!(readback, Default::default());
        Ok(())
    }

    /// One `valid_region` of each shape, with the settings file which
    /// strand-braid 1.0.0-rc.6 (which used toml 0.5) saved for it, the other
    /// settings being the defaults.
    fn valid_regions_and_files_saved_by_1_0_0_rc_6()
    -> Vec<(strand_http_video_streaming_types::Shape, String)> {
        use strand_http_video_streaming_types::{CircleParams, PolygonParams, Shape};
        const COMMON: &str = r#"do_update_background_model = true
polarity = "DetectAbsDiff"
alpha = 0.01
n_sigma = 7.0
bright_non_gaussian_cutoff = 255
bright_non_gaussian_replacement = 5
bg_update_interval = 200
diff_threshold = 30
use_cmp = true
max_num_points = 1
feature_window_size = 30
clear_fraction = 0.3
despeckle_threshold = 5
"#;
        let circle = CircleParams {
            center_x: 100,
            center_y: 200,
            radius: 50,
        };
        [
            (Shape::Everything, "valid_region = \"Everything\"\n"),
            (
                Shape::Circle(circle.clone()),
                "[valid_region.Circle]\ncenter_x = 100\ncenter_y = 200\nradius = 50\n",
            ),
            (
                Shape::MultipleCircles(vec![circle.clone(), circle]),
                "[[valid_region.MultipleCircles]]\ncenter_x = 100\ncenter_y = 200\nradius = 50\n\n\
                 [[valid_region.MultipleCircles]]\ncenter_x = 100\ncenter_y = 200\nradius = 50\n",
            ),
            (
                Shape::Polygon(PolygonParams {
                    points: vec![(100.0, 50.0), (600.0, 50.0), (600.0, 400.0)],
                }),
                "[valid_region.Polygon]\n\
                 points = [[100.0, 50.0], [600.0, 50.0], [600.0, 400.0]]\n",
            ),
        ]
        .into_iter()
        .map(|(region, saved)| (region, format!("{COMMON}{saved}")))
        .collect()
    }

    /// Every `valid_region` shape has to survive the trip.
    #[test]
    fn feature_detect_settings_records_every_valid_region_shape() -> eyre::Result<()> {
        for (region, _) in valid_regions_and_files_saved_by_1_0_0_rc_6() {
            let cfg = flydra_feature_detector_types::ImPtDetectCfg {
                valid_region: region.clone(),
                ..Default::default()
            };
            let buf = write_and_read_feature_detect_settings(cfg.clone())?;
            let readback: flydra_feature_detector_types::ImPtDetectCfg = toml::from_str(&buf)
                .wrap_err_with(|| format!("parsing saved {region:?}\n{buf}"))?;
            assert_eq!(readback, cfg, "{region:?} did not survive being saved");
        }
        Ok(())
    }

    /// The settings files in existing `.braidz` files were written with toml
    /// 0.5, and have to stay readable.
    #[test]
    fn reads_feature_detect_settings_saved_by_1_0_0_rc_6() -> eyre::Result<()> {
        for (region, saved) in valid_regions_and_files_saved_by_1_0_0_rc_6() {
            let cfg: flydra_feature_detector_types::ImPtDetectCfg = toml::from_str(&saved)
                .wrap_err_with(|| format!("parsing {region:?} as saved by rc.6\n{saved}"))?;
            let expected = flydra_feature_detector_types::ImPtDetectCfg {
                valid_region: region,
                ..Default::default()
            };
            assert_eq!(cfg, expected);
        }
        Ok(())
    }

    /// Released versions read the settings file with toml 0.5, so what is
    /// written has to stay within what that reads. This pins the file to what
    /// 1.0.0-rc.6 wrote, but for blank lines: toml 1 puts one before the first
    /// table as well as between tables, and for `MultipleCircles`, which is
    /// now an inline array (the same TOML data). (That toml 0.5 reads the
    /// files written here to the same values was checked by hand.)
    #[test]
    fn feature_detect_settings_are_saved_as_by_1_0_0_rc_6() -> eyre::Result<()> {
        fn without_blank_lines(s: &str) -> String {
            s.lines()
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        }
        for (region, saved_by_rc_6) in valid_regions_and_files_saved_by_1_0_0_rc_6() {
            let cfg = flydra_feature_detector_types::ImPtDetectCfg {
                valid_region: region.clone(),
                ..Default::default()
            };
            let buf = write_and_read_feature_detect_settings(cfg)?;
            let expected = match saved_by_rc_6.find("[[valid_region.MultipleCircles]]") {
                Some(i) => format!(
                    "{}[valid_region]\nMultipleCircles = [{{ center_x = 100, center_y = 200, radius = 50 }}, {{ center_x = 100, center_y = 200, radius = 50 }}]",
                    &saved_by_rc_6[..i]
                ),
                None => saved_by_rc_6,
            };
            assert_eq!(
                without_blank_lines(&buf),
                without_blank_lines(&expected),
                "{region:?} is saved differently:\n{buf}"
            );
        }
        Ok(())
    }

    #[test]
    fn test_save_braidz_on_drop() -> eyre::Result<()> {
        // create temporary dir to hold everything here.
        let root = tempfile::tempdir()?.keep(); // must manually cleanup

        let braid_root = root.join("test.braid");
        let braidz_name = root.join("test.braidz");

        {
            let cfg = StartSavingCsvConfig {
                out_dir: braid_root.clone(),
                local: None,
                local_time_zone: None,
                git_rev: "<impossible git rev>".into(),
                fps: None,
                per_cam_data: Default::default(),
                print_stats: false,
                save_performance_histograms: false,
                if_interrupted: Default::default(),
            };

            let cam_manager = ConnectedCamerasManager::new(
                &None,
                std::collections::BTreeSet::new(),
                Arc::new(AtomicBool::new(true)),
                Arc::new(AtomicBool::new(true)),
                None,
                None,
            );
            let tracking_params = Arc::new(braid_types::default_tracking_params_full_3d());
            let save_empty_data2d = false;

            let ws = WritingState::new(
                cfg,
                cam_manager.sample(),
                &None,
                tracking_params,
                save_empty_data2d,
                BraidMetadataBuilder::saving_program_name(format!("{}:{}", file!(), line!())),
            )?;

            // Check that original directory exists.
            assert!(braid_root.exists());
            // Ensure .braidz not present.
            assert!(!braidz_name.exists());

            std::mem::drop(ws);
        }

        // Check that original directory is gone.
        assert!(!braid_root.exists());

        // Check that .braidz is present.
        assert!(braidz_name.exists());

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// Start saving into a fresh directory, end it either stopped or
    /// interrupted, and report whether the `.braid` directory and the `.braidz`
    /// file exist afterwards.
    fn end_saving(
        if_interrupted: IfSavingInterrupted,
        stopped: bool,
    ) -> eyre::Result<(bool, bool)> {
        let root = tempfile::tempdir()?;
        let braid_root = root.path().join("test.braid");
        let braidz_name = root.path().join("test.braidz");

        let cfg = StartSavingCsvConfig {
            out_dir: braid_root.clone(),
            local: None,
            local_time_zone: None,
            git_rev: "<impossible git rev>".into(),
            fps: None,
            per_cam_data: Default::default(),
            print_stats: false,
            save_performance_histograms: false,
            if_interrupted,
        };
        let cam_manager = ConnectedCamerasManager::new(
            &None,
            std::collections::BTreeSet::new(),
            Arc::new(AtomicBool::new(true)),
            Arc::new(AtomicBool::new(true)),
            None,
            None,
        );
        let mut ws = WritingState::new(
            cfg,
            cam_manager.sample(),
            &None,
            Arc::new(braid_types::default_tracking_params_full_3d()),
            false,
            BraidMetadataBuilder::saving_program_name(format!("{}:{}", file!(), line!())),
        )?;
        assert!(braid_root.exists());
        ws.stopped = stopped;
        std::mem::drop(ws);

        let result = (braid_root.exists(), braidz_name.exists());
        // Whatever the outcome, nothing else may be left lying around.
        let expected_entries = usize::from(result.0) + usize::from(result.1);
        assert_eq!(std::fs::read_dir(root.path())?.count(), expected_entries);
        Ok(result)
    }

    /// Saving which was stopped on purpose always becomes a `.braidz` file.
    /// Saving which was interrupted does what its `IfSavingInterrupted` says.
    #[test]
    fn interrupted_saving_follows_its_policy() -> eyre::Result<()> {
        use IfSavingInterrupted::{Delete, KeepDir, SaveBraidz};
        // (policy, stopped) -> (directory still there, .braidz written)
        for (policy, stopped, expected) in [
            (SaveBraidz, false, (false, true)),
            (SaveBraidz, true, (false, true)),
            (Delete, false, (false, false)),
            (Delete, true, (false, true)),
            (KeepDir, false, (true, false)),
            (KeepDir, true, (false, true)),
        ] {
            assert_eq!(
                end_saving(policy, stopped)?,
                expected,
                "{policy:?}, stopped: {stopped}"
            );
        }
        Ok(())
    }

    /// Ensure that .braidz files can exceed 4GB.
    #[ignore]
    #[test]
    fn test_giant_braidz_for_zip64_support() -> eyre::Result<()> {
        let root = tempfile::tempdir()?;

        println!("saving giant files in temp dir {}", root.path().display());

        let braid_root = root.path().join("test.braid");
        let braidz_name = root.path().join("test.braidz");

        fn make_frame_data(i: u64) -> FrameDataAndPoints {
            let synced_frame = braid_types::SyncFno(i);
            FrameDataAndPoints {
                frame_data: crate::FrameData {
                    block_id: None,
                    cam_name: braid_types::RawCamName::new("cam".to_string()),
                    cam_num: braid_types::CamNum(0),
                    cam_received_timestamp: braid_types::FlydraFloatTimestampLocal::from_f64(
                        i as f64 + 0.123,
                    ),
                    device_timestamp: None,
                    synced_frame,
                    tdpt: crate::TimeDataPassthrough {
                        frame: synced_frame,
                        timestamp: None,
                    },
                    time_delta: crate::SyncedFrameCount {
                        frame: synced_frame,
                    },
                    trigger_timestamp: None,
                },
                points: vec![],
            }
        }

        // At 4.5 bytes per row, this gets us above 5_000_000_000 bytes.
        let num_rows = 1_200_000_000;

        let save_empty_data2d = true;
        {
            let cfg = StartSavingCsvConfig {
                out_dir: braid_root.clone(),
                local: None,
                local_time_zone: None,
                git_rev: "<impossible git rev>".into(),
                fps: None,
                per_cam_data: Default::default(),
                print_stats: false,
                save_performance_histograms: false,
                if_interrupted: Default::default(),
            };

            let cam_manager = ConnectedCamerasManager::new(
                &None,
                std::collections::BTreeSet::new(),
                Arc::new(AtomicBool::new(true)),
                Arc::new(AtomicBool::new(true)),
                None,
                None,
            );
            let tracking_params = Arc::new(braid_types::default_tracking_params_full_3d());

            let mut ws = WritingState::new(
                cfg,
                cam_manager.sample(),
                &None,
                tracking_params,
                save_empty_data2d,
                BraidMetadataBuilder::saving_program_name(format!("{}:{}", file!(), line!())),
            )?;

            // Check that original directory exists.
            assert!(braid_root.exists());
            // Ensure .braidz not present.
            assert!(!braidz_name.exists());

            // Save a lot of data
            for i in 0..num_rows {
                if i % 10_000_000 == 0 {
                    println!(
                        "writing {}/{}: {}%",
                        i,
                        num_rows,
                        i as f64 / num_rows as f64 * 100.0
                    );
                }
                ws.save_data_2d_distorted(make_frame_data(i))?;
            }

            std::mem::drop(ws);
        }

        // Check that original directory is gone.
        assert!(!braid_root.exists());

        // Check that .braidz is present.
        assert!(braidz_name.exists());

        let metadata = std::fs::metadata(&braidz_name)?;
        println!("metadata.len() {}", metadata.len());
        assert!(metadata.len() > 5_000_000_000);

        let zip_reader = std::fs::File::open(braidz_name)?;
        let mut zip_archive = zip::ZipArchive::new(zip_reader)?;

        let data2d_fname = format!("{}.gz", braid_types::DATA2D_DISTORTED_CSV_FNAME);

        let gz_rdr = zip_archive.by_name(&data2d_fname)?;

        let raw_csv_rdr = libflate::gzip::Decoder::new(gz_rdr)?;
        let csv_rdr = csv::Reader::from_reader(raw_csv_rdr);
        let csv_rdr2 = csv_rdr.into_deserialize();

        let mut count = 0;
        for (i, row) in csv_rdr2.into_iter().enumerate() {
            if i % 10_000_000 == 0 {
                println!(
                    "reading {}/{}: {}%",
                    i,
                    num_rows,
                    i as f64 / num_rows as f64 * 100.0
                );
            }
            let actual: braid_types::Data2dDistortedRow = row?;
            let mut expected_rows = make_frame_data(i as u64).into_save(save_empty_data2d);
            assert_eq!(expected_rows.len(), 1);
            let expected = expected_rows.pop().unwrap();
            let actual: braid_types::Data2dDistortedRowF32 = actual.into();
            assert_eq!(actual.frame, expected.frame);
            count += 1;
        }

        assert_eq!(count, num_rows);

        Ok(())
    }
}
