// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use strand_dynamic_frame::DynamicFrameOwned;

mod movie_writer_thread;

/// The same codec arguments in the form [`ffmpeg_writer`] takes.
pub(crate) fn to_ffmpeg_writer_args(
    args: &strand_cam_remote_control::FfmpegCodecArgs,
) -> ffmpeg_writer::FfmpegCodecArgs {
    ffmpeg_writer::FfmpegCodecArgs {
        device_args: args.device_args.clone(),
        codec: args.codec.clone(),
        pre_codec_args: args.pre_codec_args.clone(),
        post_codec_args: args.post_codec_args.clone(),
        pixfmt: args.pixfmt.clone(),
        max_bframes: args.max_bframes,
    }
}

/// Ask this machine's ffmpeg how it records mono video with these codec
/// arguments, so recording can use the cheaper framing wherever that is safe.
///
/// See [`ffmpeg_writer::probe_mono_framing`] for what is being established and
/// why a version number will not do. Costs roughly 0.1 s and caches its answer
/// for the process, so call it when a codec is chosen -- never on the path that
/// starts a recording, which must not wait for it. An unprobed configuration
/// records correctly regardless, just with a chroma plane it may not have
/// needed.
pub fn probe_mono_framing(
    codec_args: &strand_cam_remote_control::FfmpegCodecArgs,
    width: u32,
    height: u32,
) -> ffmpeg_writer::MonoFramingProbe {
    ffmpeg_writer::probe_mono_framing(&to_ffmpeg_writer_args(codec_args), width, height)
}

/// Try the recording encoder on one camera frame. The null muxer discards
/// the encoded packets, so the startup check never saves camera data.
pub fn test_ffmpeg_encoder(
    args: &strand_cam_remote_control::FfmpegCodecArgs,
    frame: &strand_dynamic_frame::DynamicFrame,
) -> std::result::Result<(), ffmpeg_writer::Error> {
    let output = ffmpeg_writer::FfmpegOutput::FileWithFormat {
        fname: "-".into(),
        format: "null".into(),
    };
    let mut sink =
        ffmpeg_writer::FfmpegFrameSink::new(frame, &to_ffmpeg_writer_args(args), (30, 1), output)?;
    sink.send(frame)?;
    sink.close()
}

/// Possible errors
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io error: {source}")]
    IoError {
        #[from]
        source: std::io::Error,
    },
    #[error("mp4 writer error: {0}")]
    Mp4WriterError(#[from] mp4_writer::Error),
    #[error("WorkerDisconnected")]
    WorkerDisconnected,
    #[error("AlreadyClosed")]
    AlreadyClosed,
    #[error(transparent)]
    RecvError(#[from] std::sync::mpsc::RecvError),
    #[error("already done")]
    AlreadyDone,
    #[error("disconnected")]
    Disconnected,
    #[error("filename does not end with '.mp4'")]
    FilenameDoesNotEndWithMp4,
    #[error("ffmpeg rewriter error {0}")]
    FfmpegReWriterError(#[from] ffmpeg_rewriter::Error),
    #[error("error loading CUDA or nvidia-encode: {0}")]
    NvEncLoad(String),
    #[error("error starting nvidia-encode: {0}")]
    NvEncStart(String),
}

type Result<T> = std::result::Result<T, Error>;

/// From outside the worker thread, check if we received an error from the
/// thread.
macro_rules! poll_err {
    ($err_rx: expr_2021) => {{
        // Recover from a poisoned lock rather than panicking: a panic here
        // would propagate out of `write`/`finish` and take down the process.
        if let Some(e) = $err_rx.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return Err(e);
        }
    }};
}

/// A writer which will save a movie in a background thread.
///
/// [Self::new] will spawn the thread and the methods [Self::write] and
/// [Self::finish] return immediately, even though their work is not done.
pub struct BgMovieWriter {
    tx: std::sync::mpsc::SyncSender<Msg>,
    is_done: bool,
    err_from_worker: Arc<Mutex<Option<Error>>>,
}

impl BgMovieWriter {
    /// This spawns the writer thread.
    ///
    /// - `format_str_mp4` determines the filename used after formatting with
    ///   `strand_datetime_conversion::format_compat`.
    /// - `recording_config` specifies the recording method and configuration
    /// - `queue_size` is the number of frames that can be buffered before
    ///   frames will be dropped.
    /// - `data_dir`, if specified, will be the directory location of the saved
    ///   file.
    pub fn new(
        recording_config: strand_cam_remote_control::RecordingConfig,
        queue_size: usize,
        mp4_path: PathBuf,
    ) -> Self {
        // Create an Arc<Mutex<Option<Error>>> to hold a potential error from
        // the to-be-spawned writer thread.
        let err_to_launcher = Arc::new(Mutex::new(None));
        let err_from_worker = err_to_launcher.clone();
        // Create a channel to send data into the writer thread.
        let (tx, rx) = std::sync::mpsc::sync_channel::<Msg>(queue_size);
        // Spawn the writer thread
        std::thread::spawn(move || {
            // Runs until the movie is done.
            movie_writer_thread::writer_thread_loop(recording_config, err_to_launcher, rx, mp4_path)
        });
        Self {
            tx,
            is_done: false,
            err_from_worker,
        }
    }

    /// Enqueue the frame and timestamp for writing to the background thread.
    ///
    /// If the background writer thread has previously encountered an error,
    /// this will return that previously-encountered error.
    pub fn write<TS>(&mut self, frame: Arc<DynamicFrameOwned>, timestamp: TS) -> Result<()>
    where
        TS: Into<jiff::Timestamp>,
    {
        let timestamp = timestamp.into();
        poll_err!(self.err_from_worker);
        if self.is_done {
            return Err(Error::AlreadyDone);
        }
        let msg = Msg::Write((frame, timestamp));
        // This will only succeed if the channel is not full. It will not block.
        match self.tx.try_send(msg) {
            Ok(()) => {}
            Err(std::sync::mpsc::TrySendError::Full(_msg)) => {
                tracing::warn!("Dropping frame to save: channel full");
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_msg)) => {
                return Err(Error::WorkerDisconnected);
            }
        }
        Ok(())
    }

    /// Enqueue a message telling the background thread to finish writing.
    ///
    /// If the background writer thread has previously encountered an error,
    /// this will return that previously-encountered error.
    pub fn finish(&mut self) -> Result<()> {
        poll_err!(self.err_from_worker);
        self.is_done = true;
        let tx = self.tx.clone();
        // We want to send the finish message without fail, so spawn a new
        // thread which blocks until the message can be sent. If we don't spawn
        // a new thread, the writer thread could be busy and block. If we don't
        // block on sending, a full channel could cause the finish message to be
        // dropped.
        std::thread::spawn(move || {
            // If the receiver has disconnected (e.g. the writer thread already
            // exited after an error), there is nothing to finish. Do not panic.
            if tx.send(Msg::Finish).is_err() {
                tracing::debug!("writer thread already gone; nothing to finish");
            }
        });
        Ok(())
    }
}

pub(crate) enum Msg {
    Write((Arc<DynamicFrameOwned>, jiff::Timestamp)),
    Finish,
}

#[cfg(test)]
mod tests {
    use super::*;
    use machine_vision_formats::PixFmt;
    use strand_dynamic_frame::DynamicFrameOwned;

    type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    #[test]
    fn ffmpeg_encoder_probe_checks_exit_status() -> TestResult {
        let frame =
            DynamicFrameOwned::from_buf(64, 32, 64, vec![0; 64 * 32], PixFmt::Mono8).unwrap();
        let probe = |codec: &str| {
            test_ffmpeg_encoder(
                &strand_cam_remote_control::FfmpegCodecArgs {
                    codec: Some(codec.to_owned()),
                    ..Default::default()
                },
                &frame.borrow(),
            )
        };
        probe("libx264")?;
        assert!(probe("nonexistent_strand_cam_encoder").is_err());
        Ok(())
    }

    /// Regression test: a writer error in the background thread must be
    /// reported as an `Err` from the launcher-side methods, never as a panic.
    ///
    /// Previously the error-reporting path panicked on the first error (and
    /// poisoned the shared error mutex), which propagated out and took down the
    /// whole process. Here we force `create_writer` to fail inside the worker
    /// thread by giving the ffmpeg writer a filename that does not end in
    /// `.mp4` (this fails before any external `ffmpeg` process is spawned).
    #[test]
    fn writer_error_is_reported_without_panic() -> TestResult {
        let cfg = strand_cam_remote_control::RecordingConfig::default();
        let bad_path = std::env::temp_dir().join("bg_movie_writer_test.not_mp4");
        let mut wtr = BgMovieWriter::new(cfg, 10, bad_path);

        let frame =
            Arc::new(DynamicFrameOwned::from_buf(4, 4, 4, vec![0u8; 16], PixFmt::Mono8).unwrap());
        let ts = jiff::Timestamp::now();

        // Enqueue frames until the worker's error surfaces on the launcher
        // side. This must arrive as an `Err`, never as a panic.
        let mut got_err = false;
        for _ in 0..200 {
            if wtr.write(frame.clone(), ts).is_err() {
                got_err = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(got_err, "expected the writer error to be reported");

        // Further calls must still behave gracefully (the mutex must not be
        // poisoned) and must not panic.
        let _ = wtr.write(frame, ts);
        wtr.finish()?;
        Ok(())
    }

    /// The names in `dir`, sorted.
    fn names_in(dir: &std::path::Path) -> std::io::Result<Vec<std::ffi::OsString>> {
        let mut names = std::fs::read_dir(dir)?
            .map(|entry| entry.map(|e| e.file_name()))
            .collect::<std::io::Result<Vec<_>>>()?;
        names.sort();
        Ok(names)
    }

    /// Poll until `done()` holds. The writer works in its own thread.
    fn wait_until(what: &str, done: impl Fn() -> TestResult<bool>) -> TestResult {
        for _ in 0..1000 {
            if done()? {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err(format!("timed out waiting until {what}").into())
    }

    #[test]
    fn ffmpeg_libx264_recording() -> TestResult {
        check_ffmpeg_recording("libx264")
    }

    #[test]
    #[ignore = "requires an NVIDIA GPU and ffmpeg with h264_nvenc"]
    fn ffmpeg_nvenc_recording() -> TestResult {
        check_ffmpeg_recording("h264_nvenc")
    }

    fn check_ffmpeg_recording(codec: &str) -> TestResult {
        use strand_cam_remote_control::{
            FfmpegRecordingConfig, RecordingConfig, RecordingFrameRate,
        };

        let dir = tempfile::tempdir()?;
        let path = dir.path().join("recording.mp4");
        let mut cfg = FfmpegRecordingConfig {
            max_framerate: RecordingFrameRate::Unlimited,
            ..Default::default()
        };
        cfg.codec_args.codec = Some(codec.into());
        let frame = Arc::new(
            DynamicFrameOwned::from_buf(640, 480, 640, vec![128; 640 * 480], PixFmt::Mono8)
                .unwrap(),
        );
        test_ffmpeg_encoder(&cfg.codec_args, &frame.borrow())?;
        let mut writer = BgMovieWriter::new(RecordingConfig::Ffmpeg(cfg), 10, path.clone());
        let start = jiff::Timestamp::now();
        for i in 0..3 {
            writer.write(
                frame.clone(),
                start + jiff::SignedDuration::from_millis(40 * i),
            )?;
        }
        writer.finish()?;
        wait_until("FFmpeg recording is complete", || {
            if let Some(err) = writer.err_from_worker.lock().unwrap().take() {
                return Err(err.into());
            }
            Ok(path.is_file())
        })?;
        let decoded = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(path)
            // Number the frames one second apart and write one frame per
            // second, so that each comes out exactly once whatever its
            // timestamp. No option says so directly in every FFmpeg we run
            // on: `-fps_mode` is new in 5.1, and `-vsync` is gone after 8.0.
            .args([
                "-vf",
                "setpts=N/TB",
                "-r",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-f",
                "rawvideo",
                "-",
            ])
            .output()?;
        assert!(
            decoded.status.success(),
            "{}",
            String::from_utf8_lossy(&decoded.stderr)
        );
        let pixels = 640 * 480;
        let frame_len = pixels * 3 / 2;
        assert_eq!(decoded.stdout.len(), 3 * frame_len);
        for frame in decoded.stdout.chunks_exact(frame_len) {
            assert!(
                frame[pixels..].iter().all(|c| c.abs_diff(128) <= 4),
                "non-neutral chroma"
            );
        }
        Ok(())
    }

    /// A recording made by a built-in encoder is written as
    /// `<name>.mp4.partial`, and is at `<name>.mp4` only once it is finished.
    #[test]
    fn recording_is_at_its_own_name_only_when_finished() -> TestResult {
        use strand_cam_remote_control::{
            Mp4Codec, Mp4RecordingConfig, RecordingConfig, RecordingFrameRate,
        };

        let dir = tempfile::tempdir()?;
        let mp4_path = dir.path().join("movie.mp4");
        let cfg = RecordingConfig::Mp4(Mp4RecordingConfig {
            codec: Mp4Codec::H264LessAvc,
            max_framerate: RecordingFrameRate::Unlimited,
            h264_metadata: None,
        });
        let mut wtr = BgMovieWriter::new(cfg, 10, mp4_path.clone());

        let frame = Arc::new(
            DynamicFrameOwned::from_buf(32, 16, 32, vec![0u8; 32 * 16], PixFmt::Mono8).unwrap(),
        );
        let start = jiff::Timestamp::now();
        for i in 0..3 {
            wtr.write(
                frame.clone(),
                start + jiff::SignedDuration::from_millis(40 * i),
            )?;
        }

        wait_until("the recording has started", || {
            Ok(names_in(dir.path())? == ["movie.mp4.partial"])
        })?;

        wtr.finish()?;
        wait_until("the recording is in place", || {
            Ok(names_in(dir.path())? == ["movie.mp4"])
        })?;
        assert!(std::fs::metadata(&mp4_path)?.len() > 0);
        Ok(())
    }
}
