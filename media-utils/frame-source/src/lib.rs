// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::path::PathBuf;

use strand_dynamic_frame::{DynamicFrame, DynamicFrameOwned};

pub mod pv_tiff_stack;
use pv_tiff_stack::TiffImage;
use serde::{Deserialize, Serialize};
pub mod fmf_source;
mod h264_annexb_splitter;
pub mod h264_poc;
pub mod h264_source;
pub mod mp4_source;
mod opt_openh264_decoder;
pub mod srt_reader;
pub mod strand_cam_mkv_source;

mod ntp_timestamp;

#[derive(thiserror::Error, Debug)]
pub enum Error {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("SRT file {path} is malformed starting around line {line}")]
    SrtParseError { path: PathBuf, line: usize },
    #[error("expected SPS not found")]
    ExpectedSpsNotFound,
    #[error("expected PPS not found")]
    ExpectedPpsNotFound,
    #[error("fmf file with not enough data")]
    FmfWithNotEnoughData,
    #[error("JSON parse error")]
    JsonParseError,
    #[error("expected tiff image")]
    ExpectedTiffImage,
    #[error("no files found with pattern")]
    NoFilesFound,
    #[error("unsupported for estimating luminance range")]
    UnsupportedForEsimatingLuminangeRange,
    #[error("imagej data expected to be bytes")]
    ImageJDataExpectedToBeBytes,
    #[error("failed to read metadata")]
    FailedToReadMetadata,
    #[error("exif metadata does not start with expected magic string")]
    ExifMetadataFailsMagic,
    #[error("Skipping frames with H264 file is not supported.")]
    SkippingFramesNotSupported,
    #[error("Not implemented: {0}")]
    NotImplemented(&'static str),
    #[error("Requested SRT file as timestamp source, but no .srt file path given.")]
    NoSrtPathGiven,
    #[error("H264Error: {0}")]
    H264Error(&'static str),
    #[error("unexpected error reading NAL unit {nal_location_index} SEI: {e:?}")]
    H264Nal {
        nal_location_index: usize,
        e: h264_reader::rbsp::BitReaderError,
    },
    #[error("PPS error {0}")]
    H264Pps(String),
    #[error("H264 timestamp error {0}")]
    H264TimestampError(String),
    #[error("H264 POC error {0}")]
    H264Poc(String),
    #[error("H264 UDU error {0}")]
    UduError(String),
    #[error("unexpected payload length")]
    UnexpectedPayloadLength,
    #[error("unexpected start code emulation prevention byte")]
    UnexpectedStartCodeByte,
    #[error("MP4 source error: {0}")]
    Mp4SourceError(#[from] mp4_source::Mp4SourceError),
    #[error("strand camera MKV source error: {0}")]
    StrandMkvSourceError(#[from] strand_cam_mkv_source::StrandMkvSourceError),
    #[error(
        "{timestamp_source:?} timestamps were requested, but {file_type} files do not contain any."
    )]
    TimestampSourceNotInFileType {
        timestamp_source: TimestampSource,
        file_type: &'static str,
    },
    #[error("srt file given, but not supported for this file type")]
    NoSrtSupportForFileType,
    #[error("input {0} is a file, but the extension was not recognized.")]
    UnknownExtensionForFile(PathBuf),
    #[error(
        "Attempting to open \"{0}\" as directory with TIFF stack failed because it is not a directory."
    )]
    TiffStackNotDir(PathBuf),
    #[error("{0}")]
    FmfError(#[from] fmf::FMFError),
    #[error("{0}")]
    PatternError(#[from] glob::PatternError),
    #[error("{0}")]
    GlobError(#[from] glob::GlobError),
    #[error("{0}")]
    JiffError(#[from] jiff::Error),
    #[error("{0}")]
    TiffError(#[from] tiff::TiffError),
    #[error("{0}")]
    TryFromIntError(#[from] std::num::TryFromIntError),
    #[error("{0}")]
    ParseIntError(#[from] std::num::ParseIntError),
    #[error("{0}")]
    ExifError(#[from] exif::Error),
    #[error("{0}")]
    FromUtf8Error(#[from] std::string::FromUtf8Error),
    #[error("{0}")]
    SerdeJsonError(#[from] serde_json::Error),
    #[error("{0}")]
    MkvStrandError(#[from] mkv_strand_reader::Error),
    #[cfg(feature = "openh264")]
    #[error("OpenH264Error: {0}")]
    OpenH264Error(#[from] openh264::Error),
    #[cfg(feature = "openh264")]
    #[error("OpenH264 failed to decode H.264 frame {frame}: {source}{hint}")]
    H264DecodeFailed {
        frame: usize,
        /// Extra diagnostic context appended to the message, e.g. a note that
        /// the stream's chroma subsampling is unsupported. Empty when there is
        /// no likely-cause hint to offer.
        hint: String,
        #[source]
        source: openh264::Error,
    },
    #[error("Mp4Error: {0}")]
    Mp4Error(#[from] mp4::Error),
    #[error("PreParserError: {0}")]
    PreParserError(eyre::Report),
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(feature = "openh264")]
pub const COMPILED_WITH_OPENH264: bool = true;
#[cfg(not(feature = "openh264"))]
pub const COMPILED_WITH_OPENH264: bool = false;

/// A source of FrameData
///
/// The `frame0_time` method return value is an `Option` because we want to be
/// able to parse sources without an absolute time for the first frame, such as
/// normal MP4 video files. Similarly, we do not have a `len` method indicating
/// number of frames because some sources (e.g. an .h264 file) do not store how
/// many frames they have but rather must be parsed from beginning to end.
pub trait FrameDataSource {
    /// Get the width of the source images, in pixels.
    fn width(&self) -> u32;
    /// Get the height of the source images, in pixels.
    fn height(&self) -> u32;
    fn camera_name(&self) -> Option<&str> {
        None
    }
    fn gamma(&self) -> Option<f32> {
        None
    }
    /// Get the timestamp of the first frame.
    ///
    /// Note that (in case they can differ), this is the time
    /// of the first frame rather than the creation time
    /// in the metadata.
    fn frame0_time(&self) -> Option<jiff::ZonedDateTime>;
    /// Get the average framerate
    ///
    /// Value in frames per second.
    fn average_framerate(&self) -> Option<f64>;
    /// Set source to skip the first N frames.
    ///
    /// Note that this resets frame0_time accordingly.
    fn skip_n_frames(&mut self, n_frames: usize) -> Result<()>;
    /// Skip the frames before `time`, if the source can do so without decoding
    /// them all. Otherwise, do nothing.
    ///
    /// This only saves time. Callers must check [`Self::frame0_time`], which
    /// is reset accordingly.
    fn skip_to_time_if_fast(&mut self, _time: jiff::Timestamp) -> Result<()> {
        Ok(())
    }
    /// Scan over the input images and estimate the luminance range
    ///
    /// Returns Ok<(min, max)> when successful.
    fn estimate_luminance_range(&mut self) -> Result<(u16, u16)>;
    /// Whether timestamps are available.
    ///
    /// If no timestamp is available, the frame "timestamp" with contain a
    /// fraction of completeness.
    fn has_timestamps(&self) -> bool;
    /// A string describing the source of the timestamp data
    fn timestamp_source(&self) -> &str;
    /// Set when an SRT-file timestamp source ran out of usable stanzas
    /// before covering every frame in the container, in which case the
    /// source was truncated to the last complete group of pictures a stanza
    /// is available for every frame of. `None` for sources not using an SRT
    /// file, or when the SRT covered every frame.
    fn srt_truncation(&self) -> Option<h264_source::SrtTruncation> {
        None
    }
    /// Get an iterator over all frames in **decode order** (the order samples
    /// are stored in the stream).
    ///
    /// For streams with B-frames this is *not* presentation order: the reported
    /// per-frame [`Timestamp`]s are not monotonic in this order. Decode order is
    /// what you want when feeding an H.264 decoder or re-muxing an H.264
    /// bitstream (where reordering is reconstructed from per-sample composition
    /// offsets). If you want frames in display order, use
    /// [`Self::presentation_order_iter`].
    fn decode_order_iter<'a>(&'a mut self) -> Box<dyn Iterator<Item = Result<FrameData>> + 'a>;

    /// Get an iterator over all frames in **presentation (display) order**, with
    /// monotonically non-decreasing timestamps.
    ///
    /// The default implementation is the identity over
    /// [`Self::decode_order_iter`], which is correct for every source without
    /// inter-frame reordering (FMF, TIFF, and H.264 without B-frames). Sources
    /// that can reorder (H.264) override this to buffer and reorder frames.
    ///
    /// Returns an error up front when display order cannot be recovered (e.g. a
    /// raw Annex B `.h264` stream carrying neither per-sample timestamps nor a
    /// decodable picture order count), so callers fail loudly rather than
    /// silently receiving decode order.
    fn presentation_order_iter<'a>(
        &'a mut self,
    ) -> Result<Box<dyn Iterator<Item = Result<FrameData>> + 'a>> {
        Ok(self.decode_order_iter())
    }
}

/// A single frame of data, including `image` and `timestamp` fields.
#[derive(Debug)]
pub struct FrameData {
    /// This is often called "PTS" (presentation time stamp).
    timestamp: Timestamp,
    image: ImageData,
    buf_len: usize,
    /// The number of the frame in the source, in **decode order**.
    ///
    /// Starts with 0. For streams with B-frames, decode order differs from
    /// presentation (display) order, so this is *not* the display position; see
    /// [`FrameData::poc`] and [`FrameDataSource::presentation_order_iter`].
    idx: usize,
    /// The frame's picture order count (POC) within its coded video sequence,
    /// when known (H.264 sources only). This is the bitstream's own signal of
    /// *display order*: within a coded video sequence, sorting frames by `poc`
    /// yields presentation order. It is a relative rank, not a time value, and
    /// resets at each IDR. `None` for sources without inter-frame reordering
    /// (FMF, TIFF) or when it could not be reconstructed.
    poc: Option<i64>,
}

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum Timestamp {
    /// The timestamp, measured as the duration elapsed since the track onset
    /// until the exposure started.
    Duration(std::time::Duration),
    /// In cases where no time is available, the fraction done.
    Fraction(f32),
}

impl Timestamp {
    pub fn unwrap_duration(&self) -> std::time::Duration {
        match self {
            Timestamp::Duration(d) => *d,
            Timestamp::Fraction(_) => {
                panic!("expected duration");
            }
        }
    }
}

impl FrameData {
    /// Get the timestamp, measured as the duration elapsed since the track onset
    /// until the exposure started.
    ///
    /// This is often called "PTS" (presentation time stamp).
    pub fn timestamp(&self) -> Timestamp {
        self.timestamp
    }
    /// Get the image data
    pub fn image(&self) -> &ImageData {
        &self.image
    }
    /// Get the image data
    pub fn into_image(self) -> ImageData {
        self.image
    }
    /// Get the number of the bytes used in the source.
    pub fn num_bytes(&self) -> usize {
        self.buf_len
    }
    /// Get the number of the frame in the source, in decode order.
    ///
    /// Starts with 0. See the field docs on [`FrameData`] for the decode- vs
    /// presentation-order distinction.
    pub fn idx(&self) -> usize {
        self.idx
    }

    /// Get the frame's picture order count (POC), when known.
    ///
    /// See the [`FrameData::poc`] field docs. `None` for non-H.264 sources or
    /// when POC could not be reconstructed.
    pub fn poc(&self) -> Option<i64> {
        self.poc
    }

    pub fn decoded<'a>(&'a self) -> Option<DynamicFrame<'a>> {
        match &self.image {
            ImageData::Decoded(frame) => Some(frame.borrow()),
            _ => None,
        }
    }

    pub fn take_decoded(self) -> Option<DynamicFrameOwned> {
        match self.image {
            ImageData::Decoded(frame) => Some(frame),
            _ => None,
        }
    }
}

/// The image data
#[derive(Clone)]
pub enum ImageData {
    Decoded(DynamicFrameOwned),
    Tiff(TiffImage),
    EncodedH264(EncodedH264),
}

impl std::fmt::Debug for ImageData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImageData::Decoded(_) => {
                write!(f, "ImageData::Decoded")
            }
            ImageData::Tiff(_) => {
                write!(f, "ImageData::Tiff")
            }
            ImageData::EncodedH264(_) => {
                write!(f, "ImageData::EncodedH264")
            }
        }
    }
}

#[derive(Clone, PartialEq)]
pub enum H264EncodingVariant {
    /// single large buffer with Annex B headers
    AnnexB(Vec<u8>),
    /// single large buffer with AVCC headers
    Avcc(Vec<u8>),
    /// multiple buffers with just NAL unit data
    RawEbsp(Vec<Vec<u8>>),
}

impl std::fmt::Debug for H264EncodingVariant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AnnexB(buf) => write!(f, "H264EncodingVariant::AnnexB({} bytes)", buf.len()),
            Self::Avcc(buf) => write!(f, "H264EncodingVariant::Avcc({} bytes)", buf.len()),
            Self::RawEbsp(bufs) => {
                write!(f, "H264EncodingVariant::RawEbsp({} buffers)", bufs.len())
            }
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct EncodedH264 {
    pub data: H264EncodingVariant,
    pub has_precision_timestamp: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum TimestampSource {
    #[default]
    BestGuess,
    /// H264 contains FrameInfo (`strawlab.org/89H`) supplemental enhancement
    /// information NAL units and this source uses the receive time of the
    /// receiving computer. (Note the RTP time of the sender is unused.)
    FrameInfoRecvTime,
    /// H264 contains FrameInfo (`strawlab.org/89H`) supplemental enhancement
    /// information NAL units and this source uses the RTP time of the
    /// sending camera with best-guess offset to receiving computer.
    FrameInfoRtp,
    /// Use the Presentation Time Stamp (PTS) of the MP4 data.
    Mp4Pts,
    /// H264 contains "MISPmicrosectime" supplemental enhancement information
    /// NAL units and this source uses it.
    MispMicrosectime,
    /// Using timing from a specific schema of .srt files.
    SrtFile,
    /// Simply multiply frame number by average framerate
    FixedFramerate,
}

trait MyAsStr {
    fn as_str(&self) -> &'static str;
}

impl MyAsStr for Option<TimestampSource> {
    fn as_str(&self) -> &'static str {
        use TimestampSource::*;
        match self {
            Some(BestGuess) => "(best guess)",
            Some(FrameInfoRecvTime) => "FrameInfo receive time",
            Some(FrameInfoRtp) => "FrameInfo RTP",
            Some(Mp4Pts) => "MP4 PTS",
            Some(MispMicrosectime) => "MISPmicrosectime",
            Some(SrtFile) => "SRT file",
            Some(FixedFramerate) => "frame number multiplied by average frame rate",
            None => "(no timestamps)",
        }
    }
}

/// A reader opened by [FrameSourceBuilder::open]. H.264 readers retain their
/// concrete types so callers can inspect the stream before decoding frames.
pub enum OpenedSource {
    Mp4(Box<h264_source::H264Source<mp4_source::Mp4Source>>),
    AnnexB(Box<h264_source::H264Source<h264_source::H264AnnexBSource>>),
    Other(Box<dyn FrameDataSource>),
}

impl OpenedSource {
    /// Borrow the reader through the format-independent interface.
    pub fn as_source(&self) -> &dyn FrameDataSource {
        match self {
            Self::Mp4(reader) => reader.as_ref(),
            Self::AnnexB(reader) => reader.as_ref(),
            Self::Other(reader) => reader.as_ref(),
        }
    }

    /// Use the same reader through the format-independent interface.
    pub fn into_boxed(self) -> Box<dyn FrameDataSource> {
        match self {
            Self::Mp4(reader) => reader,
            Self::AnnexB(reader) => reader,
            Self::Other(reader) => reader,
        }
    }
}

/// Builder for frame sources. Use this to set various options on the frame
/// source.
pub struct FrameSourceBuilder {
    input: PathBuf,
    do_decode_h264: bool,
    timestamp_source: TimestampSource,
    srt_file_path: Option<PathBuf>,
    show_progress: bool,
}

impl FrameSourceBuilder {
    pub fn new<P: AsRef<std::path::Path>>(input: P) -> Self {
        Self {
            input: PathBuf::from(input.as_ref()),
            do_decode_h264: true,
            timestamp_source: TimestampSource::BestGuess,
            srt_file_path: None,
            show_progress: false,
        }
    }
    pub fn do_decode_h264(self, do_decode_h264: bool) -> Self {
        Self {
            do_decode_h264,
            ..self
        }
    }
    pub fn timestamp_source(self, timestamp_source: TimestampSource) -> Self {
        Self {
            timestamp_source,
            ..self
        }
    }
    pub fn srt_file_path(self, srt_file_path: Option<PathBuf>) -> Self {
        Self {
            srt_file_path,
            ..self
        }
    }
    /// Show a progress bar while opening MP4 and H.264 files, which are read
    /// completely to do so. Other file types are opened without one.
    pub fn show_progress(self, show_progress: bool) -> Self {
        Self {
            show_progress,
            ..self
        }
    }
    /// Create a [FrameDataSource]
    pub fn build_source(self) -> Result<Box<dyn FrameDataSource>> {
        Ok(self.open()?.into_boxed())
    }

    /// Detect the input format and open the reader, preserving access to
    /// H.264 stream metadata and indexed timestamps for MP4 and Annex B.
    pub fn open(self) -> Result<OpenedSource> {
        let metadata = std::fs::metadata(&self.input)?;
        if metadata.is_file() {
            let ext = self.input.extension().unwrap_or_default();
            if ext.eq_ignore_ascii_case("mp4") {
                return Ok(OpenedSource::Mp4(Box::new(
                    self.build_h264_in_mp4_source()?,
                )));
            }
            if ext.eq_ignore_ascii_case("h264") {
                if self.srt_file_path.is_some() {
                    return Err(Error::NoSrtSupportForFileType);
                }
                return Ok(OpenedSource::AnnexB(Box::new(
                    self.build_h264_annexb_source()?,
                )));
            }
            if ext.eq_ignore_ascii_case("mkv") {
                return Ok(OpenedSource::Other(Box::new(self.build_mkv_source()?)));
            }
            let path = self.input.to_string_lossy().to_ascii_lowercase();
            if path.ends_with(".fmf") || path.ends_with(".fmf.gz") {
                self.require_best_guess("FMF")?;
                return Ok(OpenedSource::Other(Box::new(fmf_source::from_path(
                    &self.input,
                )?)));
            }
            return Err(Error::UnknownExtensionForFile(self.input));
        }
        if !metadata.is_dir() {
            return Err(Error::TiffStackNotDir(self.input));
        }
        if self.srt_file_path.is_some() {
            return Err(Error::NoSrtSupportForFileType);
        }
        self.require_best_guess("TIFF")?;
        let pattern = self.input.join("*.tif");
        let stack = pv_tiff_stack::from_path_pattern(pattern.to_str().unwrap())?;
        Ok(OpenedSource::Other(Box::new(stack)))
    }

    /// Refuse an explicitly requested timestamp source for a file type which
    /// has only its own kind of timestamps, rather than silently using those.
    fn require_best_guess(&self, file_type: &'static str) -> Result<()> {
        if self.timestamp_source != TimestampSource::BestGuess {
            return Err(Error::TimestampSourceNotInFileType {
                timestamp_source: self.timestamp_source.clone(),
                file_type,
            });
        }
        Ok(())
    }

    pub fn build_h264_in_mp4_source(
        self,
    ) -> Result<h264_source::H264Source<mp4_source::Mp4Source>> {
        mp4_source::open_h264_in_mp4(
            self.input,
            self.do_decode_h264,
            self.timestamp_source,
            self.srt_file_path,
            self.show_progress,
            None,
        )
    }
    pub fn build_h264_in_mp4_source_with_preparser(
        self,
        preparser: Box<dyn h264_source::H264Preparser>,
    ) -> Result<h264_source::H264Source<mp4_source::Mp4Source>> {
        mp4_source::open_h264_in_mp4(
            self.input,
            self.do_decode_h264,
            self.timestamp_source,
            self.srt_file_path,
            self.show_progress,
            Some(preparser),
        )
    }
    /// Build a source for a raw "Annex B" `.h264` file.
    pub fn build_h264_annexb_source(
        self,
    ) -> Result<h264_source::H264Source<h264_source::H264AnnexBSource>> {
        h264_source::from_annexb_path_with_timestamp_source(
            self.input,
            self.do_decode_h264,
            self.timestamp_source,
            self.srt_file_path,
            self.show_progress,
        )
    }
    pub fn build_mkv_source(
        self,
    ) -> Result<strand_cam_mkv_source::StrandCamMkvSource<std::io::BufReader<std::fs::File>>> {
        if self.srt_file_path.is_some() {
            return Err(Error::NoSrtSupportForFileType);
        }
        strand_cam_mkv_source::mkv_source_from_path_with_timestamp_source(
            self.input,
            self.do_decode_h264,
            self.timestamp_source,
        )
    }
}
