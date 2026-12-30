// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! This module contains [writer_thread_loop], the main loop for writing a movie
//! in a background thread. Everything here runs in one thread, and
//! [writer_thread_loop] should be called from a spawned thread.

use std::{
    cell::LazyCell,
    fs::File,
    io::{Seek, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use mp4_writer::Mp4Writer;
use pending_file::PendingFile;
use strand_cam_remote_control::FfmpegRecordingConfig;
use strand_dynamic_frame::DynamicFrame;

use crate::{Error, Msg, Result};

macro_rules! thread_try {
    ($xx: expr_2021, $result: expr_2021) => {{
        match $result {
            Ok(val) => val,
            Err(e) => {
                tracing::error!("{e}");
                // Clarify type
                let x: Arc<Mutex<Option<_>>> = $xx;
                // Store the error so the launcher can poll it. Recover from a
                // poisoned lock rather than panicking (a panic here would poison
                // the mutex and take down the whole process); overwriting any
                // previous unpolled error is fine, we only report the latest.
                *x.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.into());
                return; // Exit the thread.
            }
        }
    }};
}

enum RawWriter<'lib, T>
where
    T: Write + Seek,
{
    /// The MP4 writer, and what renames `<name>.mp4.partial`, which it writes
    /// to, to `<name>.mp4` once the recording is finished. Both are `None` once
    /// that has been done.
    Mp4Writer(Option<Box<Mp4Writer<'lib, T>>>, Option<PendingFile>),
    FfmpegReWriter(Box<MyFfmpegWriter>),
}

struct MyFfmpegWriter {
    inner: Option<ffmpeg_rewriter::FfmpegReWriter>,
}

impl MyFfmpegWriter {
    /// Save using ffmpeg to filename given.
    ///
    /// It is expected that the filename ends with '.mp4'.
    fn new<P: AsRef<Path>>(mp4_filename: P, cfg: &FfmpegRecordingConfig) -> Result<Self> {
        let mp4_filename: &Path = mp4_filename.as_ref();
        if mp4_filename.extension().and_then(|x| x.to_str()) != Some("mp4") {
            return Err(Error::FilenameDoesNotEndWithMp4);
        }
        let ffmpeg_codec_args = crate::to_ffmpeg_writer_args(&cfg.codec_args);
        use strand_cam_remote_control::RecordingFrameRate::*;
        let rate = match cfg.max_framerate {
            Fps1 => Some((1, 1)),
            Fps2 => Some((2, 1)),
            Fps5 => Some((5, 1)),
            Fps10 => Some((10, 1)),
            Fps20 => Some((20, 1)),
            Fps25 => Some((25, 1)),
            Fps30 => Some((30, 1)),
            Fps40 => Some((40, 1)),
            Fps50 => Some((50, 1)),
            Fps60 => Some((60, 1)),
            Fps100 => Some((100, 1)),
            Unlimited => None,
        };
        let fwtr = ffmpeg_rewriter::FfmpegReWriter::new(
            mp4_filename,
            ffmpeg_codec_args,
            rate,
            cfg.h264_metadata.clone(),
            // This is original data. Whatever is recorded stays, to be
            // finished by `ffmpeg-rewriter-doctor` if we do not get to.
            ffmpeg_rewriter::IfUnfinished::KeepForRepair,
        )?;
        Ok(Self { inner: Some(fwtr) })
    }
    fn finish(&mut self) -> Result<()> {
        if let Some(fwtr) = self.inner.take() {
            fwtr.close()?;
        }
        Ok(())
    }
    fn write_dynamic(&mut self, frame: &DynamicFrame, timestamp: jiff::Timestamp) -> Result<()> {
        if let Some(fwtr) = self.inner.as_mut() {
            fwtr.write_dynamic_frame(frame, timestamp)?;
        } else {
            return Err(Error::AlreadyClosed);
        };

        Ok(())
    }
}

/// Create a RawWriter. Runs inside writer thread loop.
fn create_writer<'a>(
    libs_result: &'a LazyCell<std::result::Result<nvenc::Dynlibs, nvenc::NvEncError>>,
    recording_config: &strand_cam_remote_control::RecordingConfig,
    mp4_path: &'a Path,
) -> Result<RawWriter<'a, File>> {
    use strand_cam_remote_control::RecordingConfig::*;
    let raw: RawWriter<'_, File> = match &recording_config {
        Mp4(mp4_recording_config) => {
            // This is original data. It is written as `<name>.mp4.partial` and
            // renamed when the recording is finished, so that `<name>.mp4` is
            // only ever a finished recording. If we do not get that far, what
            // was recorded stays under the `.partial` name.
            let (mp4_file, pending) = PendingFile::create_original(mp4_path)?;

            let nv_enc = match &mp4_recording_config.codec {
                strand_cam_remote_control::Mp4Codec::H264NvEnc(_opts) => {
                    // Now we know nvidia-encode is wanted. In the UI, users
                    // should not be able to choose nvidia h264 unless CUDA
                    // devices are available, so failure here is unexpected -
                    // but on some hardware (e.g. Blackwell GPUs with bindings
                    // built against an older Video Codec SDK) opening the
                    // encode session fails. Return an error rather than
                    // panicking so the recording can be aborted gracefully
                    // while the camera keeps running.
                    match LazyCell::force(libs_result) {
                        Ok(libs) => match nvenc::NvEnc::new(libs) {
                            Ok(nv_enc) => Some(nv_enc),
                            Err(e) => return Err(Error::NvEncStart(e.to_string())),
                        },
                        Err(e) => return Err(Error::NvEncLoad(e.to_string())),
                    }
                }
                _ => None,
            };

            RawWriter::Mp4Writer(
                Some(Box::new(mp4_writer::Mp4Writer::new(
                    mp4_file,
                    mp4_recording_config.clone(),
                    nv_enc,
                )?)),
                Some(pending),
            )
        }
        Ffmpeg(c) => RawWriter::FfmpegReWriter(Box::new(MyFfmpegWriter::new(mp4_path, c)?)),
    };
    tracing::info!("Saving MP4 to \"{}\"", mp4_path.display());

    Ok(raw)
}

/// Save an image. Runs inside writer thread loop.
fn save_frame(
    raw: &mut RawWriter<'_, File>,
    frame: &DynamicFrame<'_>,
    stamp: jiff::Timestamp,
    last_saved_stamp: &mut Option<jiff::Timestamp>,
) -> Result<()> {
    match raw {
        RawWriter::Mp4Writer(r, _) => {
            r.as_mut()
                .ok_or(Error::AlreadyClosed)?
                .write_dynamic(frame, stamp)?;
            *last_saved_stamp = Some(stamp);
        }
        RawWriter::FfmpegReWriter(r) => {
            r.write_dynamic(frame, stamp)?;
            *last_saved_stamp = Some(stamp);
        }
    }
    Ok(())
}

/// Finish the writer. Runs inside writer thread loop.
fn finish_writer(raw: &mut RawWriter<'_, File>) -> Result<()> {
    match raw {
        RawWriter::Mp4Writer(mp4_writer, pending) => {
            if let Some(mut mp4_writer) = mp4_writer.take() {
                mp4_writer.finish()?;
                // Dropping the writer closes the file. Do that before the
                // file is renamed, which not every platform is certain to
                // allow while it is open.
            }
            if let Some(pending) = pending.take() {
                pending.commit()?;
            }
        }
        RawWriter::FfmpegReWriter(ffmpeg_wtr) => {
            ffmpeg_wtr.finish()?;
        }
    }
    Ok(())
}

pub(crate) fn writer_thread_loop(
    recording_config: strand_cam_remote_control::RecordingConfig,
    err_tx: Arc<Mutex<Option<Error>>>,
    rx: std::sync::mpsc::Receiver<Msg>,
    mp4_path: PathBuf,
) {
    {
        // Only direct NVENC needs these libraries. Keep them alive for the writer.
        let libs_result: LazyCell<_> = LazyCell::new(nvenc::Dynlibs::new);

        let mut raw: Option<RawWriter<'_, File>> = None;

        let mut last_saved_stamp: Option<jiff::Timestamp> = None;

        loop {
            match rx.recv() {
                Ok(Msg::Write((frame, stamp))) => {
                    let raw_ref = if let Some(raw_ref) = raw.as_mut() {
                        raw_ref
                    } else {
                        let wtr = thread_try!(
                            err_tx,
                            create_writer(&libs_result, &recording_config, &mp4_path)
                        );
                        raw = Some(wtr);
                        raw.as_mut().unwrap()
                    };
                    let max_framerate = recording_config.max_framerate();
                    let do_save = match last_saved_stamp {
                        None => true,
                        Some(last_stamp) => {
                            let elapsed = stamp - last_stamp;
                            elapsed
                                >= jiff::SignedDuration::try_from(max_framerate.interval()).unwrap()
                        }
                    };
                    if do_save {
                        thread_try!(
                            err_tx,
                            save_frame(raw_ref, &frame.borrow(), stamp, &mut last_saved_stamp)
                        );
                    }
                }
                Ok(Msg::Finish) | Err(std::sync::mpsc::RecvError) => {
                    // Either an explicit Finish message was sent or the sender
                    // closed the channel. In either case, close the MP4 file.
                    if let Some(raw_ref) = raw.as_mut() {
                        thread_try!(err_tx, finish_writer(raw_ref));
                        tracing::info!("MP4 saving complete.");
                    } else {
                        tracing::error!("MP4 never started, but finish command received.");
                    }
                    return; // end the thread
                }
            };
        }
    }
}
