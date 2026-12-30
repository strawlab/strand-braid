// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Convert FMF and legacy MKV videos saved by Strand Cam, existing MP4 videos,
//! and Tiff Images saved by Micromanager from Photometrics cameras into MP4
//! videos of the format saved by Strand Cam.
use std::{
    mem::DropGuard,
    path::{Path, PathBuf},
    time::Duration,
};

use clap::{Parser, ValueEnum};
use eyre::{Result, WrapErr};

use indicatif::{HumanBytes, HumanDuration, ProgressBar, ProgressStyle};
use ordered_float::NotNan;

use strand_cam_remote_control::H264Metadata;

use frame_source::{FrameData, FrameDataSource, ImageData, fmf_source, pv_tiff_stack};
use pending_file::PendingFile;
use strand_dynamic_frame::DynamicFrame;
use tiff_decoder::HdrConfig;

const N_FRAMES_TO_COMPUTE_FPS: usize = 100;

/// This program converts an input frame source into an output MP4 file (or a
/// PNG sequence if --export-pngs option is used).
///
/// It assumes that the input has a fixed framerate and encodes this into the
/// output file. Skipped frames are filled to maintain original timing. The
/// target framerate is computed from the first frames.
///
/// The --skip and --take options can adjust which frames go into the output
/// movie.
///
/// Metadata from Strand Camera is preserved when saving to MP4, but lost when
/// saving to a PNG sequence.
///
/// Large deviations of the data from the nominal framerate result in an error.
#[derive(Parser, Debug)]
#[command(author, version, about)]
pub struct Cli {
    /// Input. Either file (e.g. `file.mp4`) or TIFF image directory. The first
    /// TIFF file in a TIFF image directory is also accepted.
    ///
    /// For a TIFF image directory, images will be ordered alphabetically.
    #[arg(short, long)]
    input: String,

    /// Output filename when the output is an mp4 file or output directory when the output
    /// is a image sequence of PNG files.
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Export frames as a PNG image sequence (instead of mp4).
    ///
    /// This discards frame timestamps.
    #[arg(long)]
    export_pngs: bool,

    /// Choose how to encode the MP4 video.
    ///
    /// By default, copy existing H.264 video from MP4 or MKV without
    /// re-encoding. For uncompressed MKV, FMF and TIFF stacks, use
    /// `less-avc` (lossless for Mono8). To encode with FFmpeg, use
    /// `--encoder ffmpeg` and optionally `--ffmpeg-codec`.
    ///
    /// Cannot be combined with `--export-pngs`.
    #[arg(long, value_enum)]
    encoder: Option<Encoder>,

    /// The video codec ffmpeg encodes with, when `--encoder ffmpeg` is given.
    ///
    /// Any encoder the installed ffmpeg offers, e.g. `libx264` or `h264_vaapi`.
    #[arg(long, default_value = "libx264")]
    ffmpeg_codec: String,

    /// Limit the number of frames to process
    #[arg(long)]
    take: Option<usize>,

    /// Do not delete output movie in case of error
    #[arg(long)]
    truncate_on_error: bool,

    /// Show timestamps
    #[arg(long)]
    show_timestamps: bool,

    /// Ignore timing, just copy the data without trying to normalize timing
    ///
    /// (This is ignored when --export-pngs is set.)
    #[arg(long)]
    ignore_timing: bool,

    /// Skip this many frames at the start of the source data
    #[arg(long)]
    skip: Option<usize>,

    /// Hide the progress bar
    #[arg(long)]
    no_progress: bool,

    /// Overwrite existing output.
    #[arg(long)]
    overwrite: bool,

    /// Milliseconds between frames.
    ///
    /// If not set, an average computed from the first frames is used.
    #[arg(long)]
    frame_interval_msec: Option<f64>,

    /// Milliseconds of imprecision to accept in timestamp.
    ///
    /// If not set, a default value of half the frame_interval_msec is used.
    #[arg(long)]
    frame_interval_precision_msec: Option<f64>,

    /// Creation time: when the original recording started, as RFC 3339 with
    /// the UTC offset of the computer which made it, e.g.
    /// `2021-11-09T08:07:01+01:00`
    ///
    /// This is not the time of this conversion. It is saved in the output as
    /// given, with its UTC offset. If not set, the value is read from the
    /// source.
    #[arg(long, value_parser = strand_datetime_conversion::parse_rfc3339)]
    creation_time: Option<jiff::ZonedDateTime>,

    /// Configuration for dealing with high dynamic range input
    #[arg(long, default_value_t=HdrConfig::Preserve)]
    hdr_config: HdrConfig,
    /// Set to detect range of luminance in input
    #[arg(long)]
    hdr_autodetect_range: bool,
    /// Set range of luminance in input
    #[arg(long)]
    hdr_range: Option<MinMax>,
    // The fill option is currently disabled because there is only one choice at
    // the moment. Zebra would be the best choice in general.
    // /// Set the method to fill missing space when frame skipped.
    // #[arg(long, value_enum, default_value_t = FillMethod::Repeat)]
    // fill: FillMethod,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, ValueEnum, Debug)]
enum Encoder {
    /// The less-avc uncompressed H264 encoder. Lossless for mono8 input; color
    /// input is stored as YCbCr 4:2:0.
    LessAvc,
    /// The less-avc uncompressed H264 encoder, storing rgb8 input losslessly
    /// as 4:4:4 RGB. ffmpeg decodes this, but openh264, web browsers and most
    /// hardware decoders do not.
    LessAvcLosslessRgb,
    /// The openh264 encoder
    OpenH264,
    /// Copy existing H264 stream
    NoneCopyExistingH264,
    /// Encode with the `ffmpeg` program, which must be installed. See
    /// `--ffmpeg-codec`.
    Ffmpeg,
    /// Deprecated direct NVENC encoder. Use `--encoder ffmpeg --ffmpeg-codec h264_nvenc`.
    NvEnc,
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct MinMax {
    min: u16,
    max: u16,
}

struct ImageSequenceWriter {
    dirname: PathBuf,
    index: usize,
}

impl ImageSequenceWriter {
    fn write_dynamic(&mut self, frame: &DynamicFrame) -> Result<()> {
        use std::io::Write;

        let file = format!("frame{:05}.png", self.index);
        let fname = self.dirname.join(file);
        let buf = frame.to_encoded_buffer(convert_image::EncoderOptions::Png)?;
        let mut fd = std::fs::File::create(fname)?;
        fd.write_all(&buf)?;
        self.index += 1;
        Ok(())
    }
}

enum FrameWriter<'a, T: std::io::Write + std::io::Seek> {
    Mp4(Box<mp4_writer::Mp4Writer<'a, T>>),
    /// `None` once finished.
    Ffmpeg(Option<Box<ffmpeg_rewriter::FfmpegReWriter>>),
    Image(ImageSequenceWriter),
}

impl<'a, T: std::io::Write + std::io::Seek> FrameWriter<'a, T> {
    fn write_dynamic(&mut self, frame: &DynamicFrame, timestamp: jiff::Timestamp) -> Result<()> {
        match self {
            Self::Mp4(x) => x.write_dynamic(frame, timestamp)?,
            Self::Ffmpeg(x) => x
                .as_mut()
                .ok_or_else(|| eyre::eyre!("the movie is already finished"))?
                .write_dynamic_frame(frame, timestamp)?,
            Self::Image(x) => x.write_dynamic(frame)?,
        }
        Ok(())
    }
    fn write_h264_buf(
        &mut self,
        data: &frame_source::H264EncodingVariant,
        width: u32,
        height: u32,
        timestamp: jiff::Timestamp,
        frame0_time: jiff::Timestamp,
        insert_precision_timestamp: bool,
    ) -> Result<()> {
        match self {
            Self::Mp4(x) => x.write_h264_buf(
                data,
                width,
                height,
                timestamp,
                frame0_time,
                insert_precision_timestamp,
            )?,
            Self::Ffmpeg(_) => {
                eyre::bail!("cannot pass an existing h264 frame through ffmpeg");
            }
            Self::Image(_) => {
                eyre::bail!("cannot decode individual h264 frame to image");
            }
        }
        Ok(())
    }
    fn finish(&mut self) -> Result<()> {
        match self {
            Self::Mp4(x) => x.finish()?,
            Self::Ffmpeg(x) => {
                if let Some(x) = x.take() {
                    x.close()?;
                }
            }
            Self::Image(_) => {}
        }
        Ok(())
    }
}

impl std::str::FromStr for MinMax {
    type Err = eyre::Report;
    fn from_str(s: &str) -> Result<Self> {
        let x: Vec<&str> = s.split('-').collect();
        if x.len() != 2 {
            eyre::bail!("Could not parse MinMax: expected exactly one '-' character.");
        }
        let mins = x[0].trim();
        let maxs = x[1].trim();
        let min: u16 = mins.parse()?;
        let max: u16 = maxs.parse()?;
        Ok(Self { min, max })
    }
}

#[test]
fn test_min_max_from_str() -> eyre::Result<()> {
    let x: MinMax = "1-2".parse()?;
    assert_eq!(x, MinMax { min: 1, max: 2 });
    Ok(())
}

impl std::fmt::Display for Encoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
        let tmp = self.to_possible_value().unwrap();
        let s = tmp.get_name();
        write!(f, "{s}")
    }
}

#[test]
fn test_encoder_get_name() -> eyre::Result<()> {
    for e in Encoder::value_variants() {
        let name = format!("{e}");
        let e2 = Encoder::from_str(&name, false).map_err(eyre::Report::msg)?;
        assert_eq!(e, &e2);
    }
    Ok(())
}

enum TimingInfo {
    Ignore,
    Desired {
        desired_interval: Duration,
        desired_precision: Duration,
    },
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, ValueEnum, Debug)]
enum FillMethod {
    // Zebra,
    // White,
    // Black,
    Repeat,
}

fn append_extension<P: AsRef<Path>>(input: P, extension: &str) -> PathBuf {
    let mut str = input.as_ref().as_os_str().to_os_string();
    str.push(extension);
    str.into()
}

fn abs_diff(a: Duration, b: Duration) -> Duration {
    a.abs_diff(b)
}

trait DisplayTimestamp {
    fn to_display(&self) -> String;
}

impl DisplayTimestamp for frame_source::Timestamp {
    fn to_display(&self) -> String {
        match self {
            frame_source::Timestamp::Duration(dur) => {
                format!("{:9.1}ms", dur.as_secs_f64() * 1000.0)
            }
            frame_source::Timestamp::Fraction(frac) => {
                format!("{:2.1}%", frac * 100.0)
            }
        }
    }
}

impl DisplayTimestamp for std::time::Duration {
    fn to_display(&self) -> String {
        format!("{:9.1}ms", self.as_secs_f64() * 1000.0)
    }
}

#[inline]
// next_dest_pts is the desired time for next frame to save to the destination
// next_src_pts is the time of the next incoming source frame
// prev_dest_pts is the previously frame previously saved to the destination
fn is_needed_now(
    next_dest_pts: Duration,
    next_src_pts: Duration,
    prev_dest_pts: Duration,
    timing_info: &TimingInfo,
) -> Result<bool> {
    if let TimingInfo::Desired {
        desired_interval,
        desired_precision,
    } = timing_info
    {
        let diff = abs_diff(next_dest_pts, next_src_pts);
        let result = diff < *desired_precision;
        tracing::debug!(
            "is_needed_now(next_dest_pts: {}, next_src_pts: {}, prev_dest_pts: {}, {}) -> next_src_pts: {} -> diff: {} -> result: {result}",
            next_dest_pts.to_display(),
            next_src_pts.to_display(),
            prev_dest_pts.to_display(),
            desired_precision.to_display(),
            next_src_pts.to_display(),
            diff.to_display(),
        );

        let last_expected = prev_dest_pts + (*desired_interval * 100);
        if next_dest_pts > last_expected {
            eyre::bail!(
                "gap in source data of more than 100 frames (next_src_pts: {}, \
                next_dest_pts: {}, prev_dest_pts: {}, desired_interval: {}, last_expected: {})",
                next_dest_pts.to_display(),
                next_src_pts.to_display(),
                prev_dest_pts.to_display(),
                desired_interval.to_display(),
                last_expected.to_display()
            );
        }

        Ok(result)
    } else {
        Ok(true)
    }
}

pub fn main() -> Result<()> {
    env_tracing_logger::init_with_default("info");
    let cli = Cli::parse();
    run_cli(cli)
}

pub fn run_cli(cli: Cli) -> Result<()> {
    if cli.encoder.is_some() && cli.export_pngs {
        eyre::bail!("Cannot specify both mp4 encoder and export image sequence.");
    }

    #[expect(unused_assignments)]
    let mut nvenc_libs = None;

    let h264_bitrate = None;

    let mut input_path = std::path::PathBuf::from(cli.input);
    let is_file = std::fs::metadata(&input_path)?.is_file();
    if is_file {
        let file_ext = input_path
            .extension()
            .and_then(|x| x.to_str())
            .map(|x| x.to_lowercase());
        if file_ext == Some("tif".into()) || file_ext == Some("tiff".into()) {
            // tif file - assume this is image sequence and use directory.
            input_path.pop();
        }
    }

    // These variables prevent the original data source from being dropped while
    // the iterator over frames maintains only a reference to it.
    let mut src: Box<dyn FrameDataSource>;
    let default_encoder;
    let output_basename;
    let mut camera_name = None;
    let mut gamma = None;
    // The time zone name which the source stores for its creation time: that
    // of the computer which made the original recording.
    let mut source_time_zone = None;

    let mut h264_already_has_metadata = false;

    let writing_app = format!("{}-{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));

    tracing::info!("input: {}", input_path.display());

    if is_file {
        output_basename = input_path.as_path().with_extension(""); // removes extension but keeps leading directory.

        let mut ext: Option<&str> = input_path.extension().and_then(|x| x.to_str());
        if ext == Some("gz")
            && let Some(input_path) = input_path.as_os_str().to_str()
            && input_path.to_lowercase().ends_with(".fmf.gz")
        {
            ext = Some("fmf.gz");
        }

        let do_decode_h264 = cli.export_pngs || cli.skip.is_some();
        match ext {
            Some("mkv") => {
                let mkv_video = frame_source::FrameSourceBuilder::new(&input_path)
                    .do_decode_h264(do_decode_h264)
                    .build_mkv_source()?;
                let metadata = &mkv_video.parsed.metadata;
                camera_name = metadata.camera_name.clone();
                gamma = metadata.gamma;
                let encoder = if mkv_video.is_uncompressed() {
                    Encoder::LessAvc
                } else {
                    Encoder::NoneCopyExistingH264
                };
                tracing::debug!("  MKV video");
                src = Box::new(mkv_video);
                default_encoder = encoder;
            }
            Some("mp4") => {
                let mp4_video = frame_source::FrameSourceBuilder::new(&input_path)
                    .do_decode_h264(do_decode_h264)
                    .build_h264_in_mp4_source()?;
                if let Some(metadata) = &mp4_video.h264_metadata {
                    camera_name = metadata.camera_name.clone();
                    gamma = metadata.gamma;
                    source_time_zone = metadata.creation_time_zone.clone();
                    h264_already_has_metadata = true;
                }
                tracing::debug!("  MP4 video");
                src = Box::new(mp4_video);
                default_encoder = Encoder::NoneCopyExistingH264;
            }
            Some("fmf") | Some("fmf.gz") => {
                let fmf_video = fmf_source::from_path(&input_path)?;
                tracing::debug!("  FMF video");
                src = Box::new(fmf_video);
                // This is lossless only for mono8 input: less-avc stores color
                // as 4:2:0 by default. `--encoder less-avc-lossless-rgb` stores
                // rgb8 losslessly, in a form fewer decoders read. No encoder
                // here offers a lossless MP4 for Bayer input.
                default_encoder = Encoder::LessAvc;
            }
            _ => {
                eyre::bail!(
                    "input {} is a file, but not a supported extension.",
                    input_path.display()
                );
            }
        }
    } else {
        let dirname = PathBuf::from(&input_path);

        output_basename = dirname.clone();

        if !std::fs::metadata(&input_path)?.is_dir() {
            eyre::bail!(
                "Attempting to open \"{}\" as directory with TIFF stack failed \
                because it is not a directory.",
                dirname.display()
            );
        }
        let pattern = dirname.join("*.tif");
        let stack = pv_tiff_stack::from_path_pattern(pattern.to_str().unwrap())?;
        tracing::debug!("  TIFF stack with {} files", stack.len());
        src = Box::new(stack);
        default_encoder = Encoder::LessAvc;
    }

    let width = src.width();
    let height = src.height();

    // If we need to skip some initial frames, do it before we compute FPS
    if let Some(skip) = cli.skip {
        tracing::info!("skipping {} initial input images", skip);
        src.skip_n_frames(skip)?;
    };

    let frame0_time = match cli.creation_time.clone() {
        Some(creation_time) => {
            // The time zone name of the source belongs to the creation time
            // of the source, not to the one given here.
            source_time_zone = None;
            creation_time
        }
        None => {
            // Get frame0_time from source after skipping first frames.
            src.frame0_time().ok_or_else(|| {
                eyre::eyre!(
                    "No timestamp could be found for first frame, but this is \
                    required (hint: use --creation-time CLI arg)"
                )
            })?
        }
    };

    let frame0_time_utc = frame0_time.timestamp();
    let mut h264_metadata = H264Metadata::new(&writing_app, frame0_time.clone());
    h264_metadata.creation_time_zone = source_time_zone;
    if let Some(ref camera_name) = camera_name {
        h264_metadata.camera_name = Some(camera_name.clone());
    }
    if let Some(gamma) = &gamma {
        h264_metadata.gamma = Some(*gamma);
    }

    let ignore_timing = cli.export_pngs || cli.ignore_timing;

    let timing_info = if !ignore_timing {
        let desired_interval = if let Some(frame_interval_msec) = cli.frame_interval_msec {
            Duration::from_nanos((frame_interval_msec * 1_000_000.0) as u64)
        } else {
            // Estimate the interval from consecutive frames in presentation
            // (display) order, so the deltas are real frame intervals rather than
            // the non-monotonic gaps that decode order gives for B-frame streams.
            let timestamps: Vec<Duration> = src
                .presentation_order_iter()?
                .take(N_FRAMES_TO_COMPUTE_FPS)
                .map(|frame_data| frame_data.map(|x| x.timestamp().unwrap_duration()))
                .collect::<frame_source::Result<Vec<Duration>>>()?;
            if timestamps.len() <= 1 {
                // at most only a single frame, so interval does not matter.
                Duration::from_nanos(1_000_000)
            } else {
                let deltas: Vec<f64> = (timestamps[1..]
                    .iter()
                    .zip(timestamps[..timestamps.len() - 1].iter()))
                .map(|(t1, t0)| t1.as_secs_f64() - t0.as_secs_f64())
                .collect();
                let deltas: Vec<NotNan<f64>> = deltas
                    .into_iter()
                    .map(NotNan::new)
                    .map(|r| r.map_err(|_e| eyre::eyre!("is nan")))
                    .collect::<Result<Vec<NotNan<f64>>>>()?;
                if deltas.len() == 1 {
                    Duration::from_secs_f64(deltas[0].into_inner())
                } else {
                    if cli.show_timestamps {
                        tracing::info!("While calculating inverval:");
                        for (fno, (delta, ts)) in deltas.iter().zip(timestamps).enumerate() {
                            tracing::info!(
                                "Frame {fno} for time: {} (interval to next: {}).",
                                ts.to_display(),
                                Duration::from_secs_f64(delta.into_inner()).to_display(),
                            );
                        }
                    }
                    let min_delta = deltas.iter().min().unwrap().into_inner();
                    let max_delta = deltas.iter().max().unwrap().into_inner();
                    if max_delta / min_delta > 1.05 {
                        eyre::bail!(
                            "Cannot estimate frame interval reliably. Frame interval varies by more than 5%. \
                        Specify with `frame_interval_msec` or set `ignore_timing`."
                        )
                    }
                    let sum_delta = deltas.iter().sum::<NotNan<f64>>().into_inner();
                    let avg_delta = Duration::from_secs_f64(sum_delta / deltas.len() as f64);
                    tracing::debug!(
                        "Average interval over first frames: {} ({} fps).",
                        avg_delta.to_display(),
                        1.0 / avg_delta.as_secs_f64()
                    );
                    avg_delta
                }
            }
        };

        let desired_precision = if let Some(msec) = &cli.frame_interval_precision_msec {
            Duration::from_nanos((msec * 1_000_000.0) as u64)
        } else {
            desired_interval / 2
        };
        TimingInfo::Desired {
            desired_interval,
            desired_precision,
        }
    } else {
        TimingInfo::Ignore
    };

    let output_fname = if let Some(cli_output) = cli.output {
        cli_output
    } else if !cli.export_pngs {
        append_extension(output_basename.as_path(), ".mp4")
    } else {
        output_basename.as_path().into()
    };

    if !cli.export_pngs && output_fname.as_path().extension() != Some(std::ffi::OsStr::new("mp4")) {
        eyre::bail!("Will not continue. Output extension not .mp4");
    }

    if !cli.overwrite && output_fname.exists() {
        eyre::bail!(
            "Will not continue, output exists: {}",
            output_fname.display()
        );
    }

    if cli.export_pngs {
        std::fs::create_dir_all(&output_fname)?;
    }

    let mut hdr_lum_range = if cli.hdr_autodetect_range {
        let (min, max) = src.estimate_luminance_range()?;
        tracing::info!("  estimated luminance range in input: {min}-{max}");
        Some((min, max))
    } else {
        None
    };

    if let Some(minmax) = cli.hdr_range {
        let MinMax { min, max } = minmax;
        tracing::info!("  input range specified: {min}-{max}");
        hdr_lum_range = Some((min, max));
    }

    h264_metadata.creation_time = frame0_time.clone();

    let encoder = if cli.export_pngs {
        Encoder::LessAvc // this is a dummy value.
    } else {
        cli.encoder.clone().unwrap_or(default_encoder)
    };

    // The codec for our own MP4 writer. ffmpeg writes its own MP4 file.
    let (codec, libs_and_nv_enc) = match encoder {
        Encoder::Ffmpeg => (None, None),
        Encoder::NoneCopyExistingH264 => (
            Some(strand_cam_remote_control::Mp4Codec::H264RawStream),
            None,
        ),
        Encoder::LessAvc => (Some(strand_cam_remote_control::Mp4Codec::H264LessAvc), None),
        Encoder::LessAvcLosslessRgb => (
            Some(strand_cam_remote_control::Mp4Codec::H264LessAvcLosslessRgb),
            None,
        ),
        Encoder::OpenH264 => {
            let codec = strand_cam_remote_control::Mp4Codec::H264OpenH264({
                let preset = if let Some(bitrate) = h264_bitrate {
                    strand_cam_remote_control::OpenH264Preset::SkipFramesBitrate(bitrate)
                } else {
                    strand_cam_remote_control::OpenH264Preset::AllFrames
                };
                strand_cam_remote_control::OpenH264Options {
                    preset,
                    debug: false,
                    error_if_cropped: false,
                }
            });
            (Some(codec), None)
        }
        Encoder::NvEnc => {
            tracing::warn!(
                "Direct NVENC encoding is deprecated. Use --encoder ffmpeg --ffmpeg-codec h264_nvenc."
            );
            nvenc_libs = Some(nvenc::Dynlibs::new()?);
            let codec = strand_cam_remote_control::Mp4Codec::H264NvEnc(Default::default());
            (
                Some(codec),
                Some(nvenc::NvEnc::new(nvenc_libs.as_ref().unwrap())?),
            )
        }
    };

    // Re-encoding paths consume frames as images, so read them in presentation
    // (display) order. The "copy existing H.264" path instead passes the encoded
    // bitstream through verbatim, which must stay in decode order (reordering
    // encoded samples would produce an invalid stream).
    let mut stack_iter: Box<dyn Iterator<Item = frame_source::Result<FrameData>>> =
        if matches!(encoder, Encoder::NoneCopyExistingH264) {
            src.decode_order_iter()
        } else {
            src.presentation_order_iter()?
        };

    if let Some(take) = cli.take {
        tracing::info!("  limiting to {} input images", take);
        stack_iter = Box::new(stack_iter.take(take))
            as Box<dyn Iterator<Item = frame_source::Result<FrameData>>>;
    };

    let mut stack_iter = stack_iter.peekable();

    let n_src_frames_expected = stack_iter.size_hint().0;

    match &timing_info {
        TimingInfo::Desired {
            desired_interval,
            desired_precision: _,
        } => tracing::info!(
            "size: {width}x{height}, start time: {frame0_time}, desired_interval: {} ({:.1} fps), num frames: {}",
            desired_interval.to_display(),
            1.0 / desired_interval.as_secs_f64(),
            n_src_frames_expected,
        ),
        TimingInfo::Ignore => tracing::info!(
            "size: {width}x{height}, start time: {frame0_time}, num frames: {}",
            n_src_frames_expected
        ),
    }

    // Custom progress bar with space at right end to prevent obscuring last
    // digit with cursor.
    let style = ProgressStyle::with_template("{wide_bar} {pos}/{len} ETA: {eta} ")?;
    let pb = ProgressBar::new(n_src_frames_expected.try_into()?).with_style(style);

    // load first file
    let read_start = std::time::Instant::now();
    let image0 = stack_iter
        .peek()
        .unwrap()
        .as_ref()
        .map_err(|e| eyre::eyre!("Error peeking at first frame: {e}"))?;

    if image0.timestamp().unwrap_duration().as_secs_f64() != 0.0 {
        eyre::bail!("Failed expectation that timestamp of first frame is 0");
    }
    // let black_frame =
    //     OwnedImage::new(width, height, width, vec![0; (width * height) as usize]).unwrap();
    // let white_frame =
    //     OwnedImage::new(width, height, width, vec![255; (width * height) as usize]).unwrap();
    // let zebra_frame = {
    //     let mut image_data = vec![0; (width * height) as usize];
    //     let stripe_width = width.min(height) as usize / 20;
    //     for (i, row) in image_data.chunks_exact_mut(width as usize).enumerate() {
    //         for j in 0..row.len() {
    //             let val = if ((j + i) % (stripe_width * 2)) > stripe_width {
    //                 255u8
    //             } else {
    //                 0u8
    //             };
    //             row[j] = val;
    //         }
    //     }
    //     OwnedImage::new(width, height, width, image_data).unwrap()
    // };

    // ---------

    let (mut output_writer, pending_mp4) = 'writer: {
        if cli.export_pngs {
            let writer = FrameWriter::Image(ImageSequenceWriter {
                dirname: output_fname.clone(),
                index: 0,
            });
            (writer, None)
        } else {
            tracing::debug!(
                "Saving metadata: {}",
                serde_json::to_string(&serde_json::to_value(&h264_metadata)?)?
            );

            let h264_metadata = match encoder {
                Encoder::NoneCopyExistingH264 => {
                    if h264_already_has_metadata {
                        None
                    } else {
                        Some(h264_metadata)
                    }
                }
                _ => Some(h264_metadata),
            };

            let Some(codec) = codec else {
                // ffmpeg encodes at a fixed frame rate. Where the frames are to
                // be put on a regular cadence, tell it that one; the capture
                // times embedded afterwards are exact either way.
                let rate = match &timing_info {
                    TimingInfo::Desired {
                        desired_interval, ..
                    } => {
                        let frames_per_1000_secs =
                            (1000.0 / desired_interval.as_secs_f64()).round();
                        Some((frames_per_1000_secs as usize, 1000))
                    }
                    TimingInfo::Ignore => None,
                };
                let ffmpeg_codec_args = ffmpeg_writer::FfmpegCodecArgs {
                    codec: Some(cli.ffmpeg_codec.clone()),
                    ..Default::default()
                };
                // Like the other encoders' output, the movie appears at its
                // destination only when it is complete. What becomes of the files
                // it is made from if it is not follows --truncate-on-error.
                let if_unfinished = if cli.truncate_on_error {
                    ffmpeg_rewriter::IfUnfinished::KeepForRepair
                } else {
                    ffmpeg_rewriter::IfUnfinished::Delete
                };
                let writer = ffmpeg_rewriter::FfmpegReWriter::new(
                    &output_fname,
                    ffmpeg_codec_args,
                    rate,
                    h264_metadata,
                    if_unfinished,
                )
                .with_context(|| format!("writing to {}", output_fname.display()))?;
                break 'writer (FrameWriter::Ffmpeg(Some(Box::new(writer))), None);
            };

            let mp4_cfg = strand_cam_remote_control::Mp4RecordingConfig {
                codec,
                max_framerate: Default::default(),
                h264_metadata,
            };

            // The movie is written beside its destination and moved there only
            // once it is complete, so that a failed or interrupted conversion
            // leaves nothing which looks like a finished movie. With
            // --truncate-on-error the user wants whatever was written to survive a
            // failure, so then it is written straight to its destination.
            let (out_fd, pending) = if cli.truncate_on_error {
                (std::fs::File::create(&output_fname), None)
            } else {
                match PendingFile::create(&output_fname) {
                    Ok((out_fd, pending)) => (Ok(out_fd), Some(pending)),
                    Err(e) => (Err(e), None),
                }
            };
            let out_fd =
                out_fd.with_context(|| format!("writing to {}", output_fname.display()))?;
            let writer = FrameWriter::Mp4(Box::new(mp4_writer::Mp4Writer::new(
                out_fd,
                mp4_cfg,
                libs_and_nv_enc,
            )?));
            (writer, pending)
        }
    };

    // A directory of PNG files cannot be moved into place in one step. Unless
    // dismissed at the end of this function, this deletes it when an error
    // makes us return early.
    let delete_png_dir_on_error = (cli.export_pngs && !cli.truncate_on_error).then(|| {
        DropGuard::new(output_fname.clone(), |path| {
            std::fs::remove_dir_all(&path).unwrap();
        })
    });

    // ---------

    let mut out_fno: u32 = 0;
    let mut next_dest_pts = Duration::from_nanos(0);

    let mut no_progress = cli.no_progress;
    if cli.show_timestamps {
        no_progress = true;
    }

    // Increment the counter from the first file (above). We do this here to be
    // after the various print statements that come in the start.
    if !no_progress {
        pb.inc(1);
    }

    let mut n_missing_frames = 0;
    let mut src_count = 0; // read one image
    let mut bytes_read = 0;
    let mut prev_frame = image0.image().clone();
    let mut peeked_into_error = false;
    let mut prev_dest_pts = image0.timestamp();
    let mut val_histogram = tiff_decoder::ValHistogram::new();

    while let Some(result_peek_source_data) = stack_iter.peek() {
        // If we will get an error, break and handle it.
        let peek_source_data = match result_peek_source_data.as_ref() {
            Ok(peek_source_data) => peek_source_data,
            Err(_) => {
                peeked_into_error = true;
                break;
            }
        };

        let next_src_pts = peek_source_data.timestamp();
        // Check if next available source image is what we need or if it is too far in the future.
        let (save_frame, save_elapsed) = if is_needed_now(
            next_dest_pts,
            next_src_pts.unwrap_duration(),
            prev_dest_pts.unwrap_duration(),
            &timing_info,
        )
        .with_context(|| {
            format!(
                "while reading source frame {} of {}",
                peek_source_data.idx(),
                n_src_frames_expected,
            )
        })? {
            if cli.show_timestamps {
                tracing::info!(
                    "Output frame {out_fno} for time: {} (source frame: {}, source time: {}).",
                    next_dest_pts.to_display(),
                    peek_source_data.idx(),
                    next_src_pts.to_display()
                );
            }

            // Use this source frame. (We know we can unwrap because we peeked.)
            let this_data = stack_iter.next().unwrap()?;
            src_count += 1;
            bytes_read += this_data.num_bytes();
            if !no_progress {
                pb.inc(1);
            }

            tracing::debug!(
                "Output frame {out_fno} from source frame {} at {}",
                src_count,
                this_data.timestamp().to_display(),
            );

            prev_dest_pts = this_data.timestamp();
            let frame_elapsed = this_data.timestamp();
            prev_frame = this_data.into_image();
            (&prev_frame, frame_elapsed.unwrap_duration())
        } else {
            if cli.show_timestamps {
                tracing::warn!(
                    "Output frame {out_fno} missing for time: {}. (Next source idx: {}, time: {})",
                    next_dest_pts.to_display(),
                    peek_source_data.idx(),
                    peek_source_data.timestamp().to_display(),
                );
            }

            tracing::debug!("Output frame {out_fno} missing from source");
            n_missing_frames += 1;

            // frame is missing in input data
            (&prev_frame, next_dest_pts)
            // Currently disabled:
            // match cli.fill {
            //     // FillMethod::Zebra => (zebra_frame.clone(), out_elapsed),
            //     // FillMethod::White => (white_frame.clone(), out_elapsed),
            //     // FillMethod::Black => (black_frame.clone(), out_elapsed),
            //     FillMethod::Repeat => (prev_frame.clone(), out_elapsed),
            // }
        };

        let frame_timestamp_tz = &frame0_time + jiff::SignedDuration::try_from(save_elapsed)?;
        let frame_timestamp_utc = frame_timestamp_tz.timestamp();
        match &save_frame {
            ImageData::Tiff(tiff_image) => {
                let frame = tiff_decoder::read_tiff_image(
                    tiff_image,
                    &cli.hdr_config,
                    hdr_lum_range,
                    &mut val_histogram,
                )?;
                output_writer.write_dynamic(&frame.borrow(), frame_timestamp_utc)?;
            }
            ImageData::Decoded(frame) => {
                output_writer.write_dynamic(&frame.borrow(), frame_timestamp_utc)?;
            }
            ImageData::EncodedH264(encoded_h264) => {
                output_writer
                    .write_h264_buf(
                        &encoded_h264.data,
                        width,
                        height,
                        frame_timestamp_utc,
                        frame0_time_utc,
                        !encoded_h264.has_precision_timestamp,
                    )
                    .with_context(|| "while writing raw h264 buffer")?;
            }
        }

        // update desired for next frame
        out_fno += 1;
        if let TimingInfo::Desired {
            desired_interval,
            desired_precision: _,
        } = &timing_info
        {
            next_dest_pts = *desired_interval * out_fno;
        }
    }

    if !no_progress {
        pb.finish_and_clear();
    }

    if peeked_into_error {
        // raise the error we saw coming
        stack_iter
            .next()
            .unwrap()
            .with_context(|| format!("reading input {}", input_path.display()))?;
    }

    // Done reading. Summarize reading.

    {
        let elapsed = read_start.elapsed();
        let bytes_per_sec = bytes_read as f64 / elapsed.as_secs_f64();
        let minmaxstr = if let Some((min, max)) = val_histogram.minmax {
            format!("Input min: {min}, Input max: {max}")
        } else {
            "".to_string()
        };

        tracing::info!(
            "Processing statistics: read {} images, {} in {} ({} per second). {n_missing_frames} missing frames. {minmaxstr}",
            src_count,
            HumanBytes(bytes_read as u64),
            HumanDuration(elapsed),
            HumanBytes(bytes_per_sec as u64),
        );
    }

    // stop saving
    output_writer.finish()?;
    std::mem::drop(output_writer);
    if let Some(pending) = pending_mp4 {
        pending.commit()?;
    }

    // Done writing. Summarize writing.

    {
        let out_bytes = std::fs::metadata(&output_fname)?.len();
        let out_bytes_per_second = out_bytes as f64 / next_dest_pts.as_secs_f64();
        let fps = out_fno as f64 / prev_dest_pts.unwrap_duration().as_secs_f64();

        tracing::info!(
            "Saved movie statistics: {out_fno} frames, codec: H264, encoder: {encoder}, size: {}, duration: {}, fps: {:.1}, byterate: {}, filename: {}",
            HumanBytes(out_bytes),
            HumanDuration(prev_dest_pts.unwrap_duration()),
            fps,
            HumanBytes(out_bytes_per_second as u64),
            output_fname.display(),
        );
    }

    if let Some(delete_png_dir_on_error) = delete_png_dir_on_error {
        DropGuard::dismiss(delete_png_dir_on_error);
    }
    Ok(())
}
