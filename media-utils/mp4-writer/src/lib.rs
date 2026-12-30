// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! # mp4-writer
//!
//! MP4 data (or in .h264 files) can be inspected with:
//!     ffprobe -select_streams v -show_packets -show_data <filename.ext>

// Regarding timestamps
//
// This code should ensure that an MP4 file with H264 video data should ideally
// have the creation time in the start metadata
// (`strand_cam_remote_control::H264Metadata`) equal to the precision time stamp of the
// initial frame. (Although, to specify the timezone, the creation time may be
// in a timezone other than UTC.)

#[cfg(feature = "nv-encode")]
use std::rc::Rc;

#[cfg(feature = "nv-encode")]
use machine_vision_formats::image_ref::ImageRefMut;
use strand_cam_remote_control::{H264_METADATA_UUID, H264Metadata, Mp4RecordingConfig};
#[cfg(feature = "nv-encode")]
use tracing::info;
use tracing::{debug, trace};

use strand_dynamic_frame::DynamicFrame;

#[cfg(feature = "nv-encode")]
use machine_vision_formats::pixel_format;

#[cfg(feature = "nv-encode")]
use nvenc::{InputBuffer, OutputBuffer, RateControlMode};

use thiserror::Error;

mod h264_annexb_split;
use h264_annexb_split::h264_annexb_split;

// The number of time units that pass in one second.
const MOVIE_TIMESCALE: u32 = 90_000;
const TRACK_ID: u32 = 1;

#[derive(Error, Debug)]
pub enum Error {
    #[error("{source}")]
    Mp4Error {
        #[from]
        source: mp4::Error,
    },
    #[error("IO error: {source}")]
    IoError {
        #[from]
        source: std::io::Error,
    },
    #[error("required h264 data (SPS or PPS) not found")]
    RequiredH264DataNotFound {},
    #[error("file already closed")]
    FileAlreadyClosed {},
    #[error("cannot encode frame when copying h264 stream")]
    RawH264CopyCannotEncodeFrame {},
    #[error("bad input data")]
    BadInputData {},
    #[error("inconsistent state")]
    InconsistentState {},
    #[error("timestamp too large")]
    TimestampTooLarge {},
    #[error("convert image error")]
    ConvertImageError(#[from] convert_image::Error),
    #[cfg(feature = "openh264")]
    #[error("openhs264 error {}", inner)]
    OpenH264Error {
        #[from]
        inner: openh264::Error,
    },
    #[cfg(not(feature = "nv-encode"))]
    #[error("no nvenc at compile time")]
    NoNvencCompiledError,
    #[cfg(feature = "nv-encode")]
    #[error("nvenc error")]
    NvencError(#[from] nvenc::NvEncError),
    #[error("nvenc libraries not loaded")]
    NvencLibsNotLoaded,
    #[error("less-avc error {}", inner)]
    LessAvcWrapperError {
        #[from]
        inner: less_avc_wrapper::Error,
    },
    #[error("y4m-writer error {0}")]
    Y4mWriterError(#[from] y4m_writer::Error),
    #[error(
        "OpenH264 would crop the {width}x{height} frame to an even width and height \
         (error_if_cropped is set)"
    )]
    OpenH264WouldCrop { width: u32, height: u32 },
    #[error(
        "NVENC would crop the {width}x{height} frame to an even width and height \
         (error_if_cropped is set)"
    )]
    NvencWouldCrop { width: u32, height: u32 },
}

#[cfg(feature = "nv-encode")]
impl From<dynlink_nvidia_encode::NvencError> for Error {
    fn from(orig: dynlink_nvidia_encode::NvencError) -> Self {
        Error::NvencError(orig.into())
    }
}

#[cfg(feature = "nv-encode")]
impl From<dynlink_cuda::CudaError> for Error {
    fn from(orig: dynlink_cuda::CudaError) -> Self {
        Error::NvencError(orig.into())
    }
}

type Result<T> = std::result::Result<T, Error>;

enum MyEncoder<'lib> {
    CopyRawH264 {
        h264_parser: H264Parser,
    },
    #[cfg(feature = "nv-encode")]
    Nvidia(NvEncoder<'lib>),
    #[cfg(not(feature = "nv-encode"))]
    #[expect(dead_code)]
    NoNvidia(std::marker::PhantomData<&'lib u8>),
    #[cfg(feature = "openh264")]
    OpenH264(Box<OpenH264Encoder>),
    LessH264(LessEncoderWrapper),
}

pub struct Mp4Writer<'lib, T>
where
    T: std::io::Write + std::io::Seek,
{
    inner: Option<WriteState<'lib, T>>,
    #[cfg(feature = "nv-encode")]
    nv_enc: Option<nvenc::NvEnc<'lib>>,
    first_sps: Option<Vec<u8>>,
    first_pps: Option<Vec<u8>>,
}

impl<'lib, T> Mp4Writer<'lib, T>
where
    T: std::io::Write + std::io::Seek,
{
    pub fn new(
        fd: T,
        config: Mp4RecordingConfig,
        #[cfg(feature = "nv-encode")] nv_enc: Option<nvenc::NvEnc<'lib>>,
    ) -> Result<Self> {
        let h264_parser = H264Parser::new(config.h264_metadata.clone());
        Ok(Self {
            inner: Some(WriteState::Configured(Box::new((fd, config, h264_parser)))),
            #[cfg(feature = "nv-encode")]
            nv_enc,
            first_sps: None,
            first_pps: None,
        })
    }

    pub fn set_first_sps_pps(&mut self, first_sps: Option<Vec<u8>>, first_pps: Option<Vec<u8>>) {
        self.first_sps = first_sps;
        self.first_pps = first_pps;
    }

    /// Low-level writer which saves a buffer which is already h264 encoded.
    ///
    /// This skips the automatic encoding which would normally be done.
    pub fn write_h264_buf<TS1, TS2>(
        &mut self,
        data: &frame_source::H264EncodingVariant,
        width: u32,
        height: u32,
        timestamp: TS1,
        frame0_time: TS2,
        insert_precision_timestamp: bool,
    ) -> Result<()>
    where
        TS1: Into<jiff::Timestamp>,
        TS2: Into<jiff::Timestamp>,
    {
        let timestamp: jiff::Timestamp = timestamp.into();
        let frame0_time: jiff::Timestamp = frame0_time.into();

        let pts = timestamp - frame0_time;
        let mp4_sample_start_time = dur2raw(&pts.try_into().unwrap());
        let precision_timestamp = insert_precision_timestamp.then_some(timestamp);
        // The sample duration is derived from consecutive presentation-time
        // deltas and no composition offset (ctts) is emitted, so this path
        // requires monotonic timestamps and cannot represent reordered streams.
        self.write_h264_sample(
            data,
            width,
            height,
            mp4_sample_start_time,
            pts,
            None,
            0,
            precision_timestamp,
        )
    }

    /// Low-level writer for already-h264-encoded frames that carries per-sample
    /// timing through from a source file: the decode duration (stts) and
    /// composition offset (ctts), rather than deriving the duration from
    /// presentation-time deltas.
    ///
    /// This is required to re-mux reordered (B-frame) streams, which store
    /// samples in decode order with non-zero composition offsets that
    /// [`Self::write_h264_buf`] cannot represent. The precise capture time is
    /// still written into the per-frame precision-timestamp SEI.
    #[expect(clippy::too_many_arguments)]
    pub fn write_h264_buf_passthrough<TS>(
        &mut self,
        data: &frame_source::H264EncodingVariant,
        width: u32,
        height: u32,
        decode_duration: std::time::Duration,
        composition_offset: jiff::SignedDuration,
        sei_timestamp: TS,
        insert_precision_timestamp: bool,
    ) -> Result<()>
    where
        TS: Into<jiff::Timestamp>,
    {
        let sei_timestamp: jiff::Timestamp = sei_timestamp.into();
        let explicit_duration = dur2raw(&decode_duration);
        let rendering_offset = composition_offset_to_raw(composition_offset);
        let precision_timestamp = insert_precision_timestamp.then_some(sei_timestamp);
        // `start_time` is ignored by the mp4 crate; the duration and composition
        // offset define the timing, so `pts` here is unused.
        self.write_h264_sample(
            data,
            width,
            height,
            0,
            jiff::SignedDuration::ZERO,
            Some(explicit_duration),
            rendering_offset,
            precision_timestamp,
        )
    }

    #[expect(clippy::too_many_arguments)]
    fn write_h264_sample(
        &mut self,
        data: &frame_source::H264EncodingVariant,
        width: u32,
        height: u32,
        mp4_sample_start_time: u64,
        pts: jiff::SignedDuration,
        explicit_duration: Option<u64>,
        rendering_offset: i32,
        precision_timestamp: Option<jiff::Timestamp>,
    ) -> Result<()> {
        let is_keyframe = parse_h264_is_idr_frame(data)?;

        let sample = match &data {
            frame_source::H264EncodingVariant::AnnexB(buf) => {
                let nals = h264_annexb_split(&buf[..]).collect();

                EbspNals {
                    pts,
                    mp4_sample_start_time,
                    is_keyframe,
                    nals,
                }
            }
            frame_source::H264EncodingVariant::Avcc(bufs) => {
                let nal_iter = iter_avcc_bufs(bufs);
                let mut nals = Vec::new();
                for nal_ebsp_bytes in nal_iter {
                    let nal_ebsp_bytes = nal_ebsp_bytes?;
                    nals.push(nal_ebsp_bytes.to_vec());
                }
                EbspNals {
                    pts,
                    mp4_sample_start_time,
                    is_keyframe,
                    nals,
                }
            }
            frame_source::H264EncodingVariant::RawEbsp(nals) => EbspNals {
                pts,
                mp4_sample_start_time,
                is_keyframe,
                nals: nals.clone(),
            },
        };

        let inner = self.inner.take();

        let mut state = match inner {
            Some(WriteState::Configured(mut mybox)) => {
                let (fd, _cfg, ref mut h264_parser) = *mybox;
                h264_parser.push_nals(
                    sample,
                    precision_timestamp,
                    explicit_duration,
                    rendering_offset,
                );

                let sps = if let Some(sps) = self.first_sps.as_ref() {
                    sps
                } else {
                    h264_parser
                        .sps
                        .as_ref()
                        .ok_or(Error::RequiredH264DataNotFound {})?
                };

                let pps = if let Some(pps) = self.first_pps.as_ref() {
                    pps
                } else {
                    h264_parser
                        .pps
                        .as_ref()
                        .ok_or(Error::RequiredH264DataNotFound {})?
                };

                let mp4_writer = start_mp4_writer(fd, sps, pps, width, height)?;
                let mp4_segment = MaybeMp4Writer::Mp4Writer(mp4_writer);
                let my_encoder = MyEncoder::CopyRawH264 {
                    h264_parser: h264_parser.clone(),
                };
                Box::new(RecordingState {
                    mp4_segment,
                    my_encoder,
                    inner: None,
                })
            }
            Some(WriteState::Recording(mut state)) => {
                match &mut state.my_encoder {
                    &mut MyEncoder::CopyRawH264 {
                        ref mut h264_parser,
                    } => {
                        h264_parser.push_nals(
                            sample,
                            precision_timestamp,
                            explicit_duration,
                            rendering_offset,
                        );
                    }
                    _ => {
                        panic!();
                    }
                }
                state
            }
            None | Some(WriteState::Finished) => {
                return inconsistent_state_err();
            }
        };

        if state.inner.is_some() {
            return inconsistent_state_err();
        }

        // `None` until the frame before this one is ready to write; emission runs
        // one frame behind so each sample's duration can be measured against its
        // successor. The last frame is emitted by `finish`.
        let sample = match &mut state.my_encoder {
            &mut MyEncoder::CopyRawH264 {
                ref mut h264_parser,
            } => h264_parser.avcc_sample(),
            _ => {
                panic!();
            }
        };

        let write_result = match (&mut state.mp4_segment, sample) {
            (_, None) => Ok(()),
            (MaybeMp4Writer::Mp4Writer(mp4_writer), Some(sample)) => mp4_writer
                .write_sample(TRACK_ID, &sample)
                .map_err(Error::from),
            _ => {
                return inconsistent_state_err();
            }
        };
        if write_result.is_err()
            && let MyEncoder::CopyRawH264 { h264_parser } = &mut state.my_encoder
        {
            h264_parser.note_write_failed();
        }
        self.inner = Some(WriteState::Recording(state));
        write_result?;

        Ok(())
    }

    pub fn write_dynamic<TS>(&mut self, frame: &DynamicFrame, timestamp: TS) -> Result<()>
    where
        TS: Into<jiff::Timestamp>,
    {
        let timestamp: jiff::Timestamp = timestamp.into();
        let inner = self.inner.take();

        match inner {
            Some(WriteState::Configured(mybox)) => {
                let (fd, cfg, h264_parser) = *mybox;

                let width = frame.width();
                let height = frame.height();

                // NVENC is given NV12, in which one chroma sample covers two
                // columns and two rows. The last column or row of a frame
                // with an odd width or height is dropped.
                #[cfg(feature = "nv-encode")]
                let (width, height) = match &cfg.codec {
                    strand_cam_remote_control::Mp4Codec::H264NvEnc(opts)
                        if width % 2 == 1 || height % 2 == 1 =>
                    {
                        if opts.error_if_cropped {
                            return Err(Error::NvencWouldCrop { width, height });
                        }
                        (width - width % 2, height - height % 2)
                    }
                    _ => (width, height),
                };

                #[cfg(feature = "nv-encode")]
                let mut opt_nv_h264_encoder = None;

                match &cfg.codec {
                    strand_cam_remote_control::Mp4Codec::H264RawStream => {}
                    strand_cam_remote_control::Mp4Codec::H264LessAvc
                    | strand_cam_remote_control::Mp4Codec::H264LessAvcLosslessRgb => {}
                    strand_cam_remote_control::Mp4Codec::H264OpenH264(_) => {}
                    #[cfg(not(feature = "nv-encode"))]
                    strand_cam_remote_control::Mp4Codec::H264NvEnc(_) => {
                        return Err(Error::NoNvencCompiledError);
                    }
                    #[cfg(feature = "nv-encode")]
                    strand_cam_remote_control::Mp4Codec::H264NvEnc(opts) => {
                        // scope for anonymous lifetime of ref
                        match &self.nv_enc {
                            Some(nv_enc) => {
                                debug!("Using codec H264 in mp4 file.");

                                // Setup the encoder.
                                let cuda_version = nv_enc.cuda_version()?;
                                info!("CUDA version {}", cuda_version);

                                let nvenc_version = nv_enc
                                    .libnvenc
                                    .api_get_max_supported_version()
                                    .map_err(nvenc::NvEncError::from)?;
                                info!(
                                    "NV_ENC version {}.{}",
                                    nvenc_version.major, nvenc_version.minor
                                );

                                // From the Nvidia SDK docs for NvEncCreateInputBuffer: "The number of input
                                // buffers to be allocated by the client must be at least 4 more than the
                                // number of B frames being used for encoding."
                                let num_bufs = 60;

                                let dev = nv_enc.libcuda.new_device(opts.cuda_device)?;

                                info!("CUDA device: {}, name: {}", opts.cuda_device, dev.name()?);
                                let ctx = dev.into_context()?;
                                let encoder: Rc<nvenc::Encoder<'lib>> =
                                    nv_enc.functions.new_encoder(ctx)?;

                                let encode = nvenc::NV_ENC_CODEC_H264_GUID;
                                // let encode = nvenc::NV_ENC_CODEC_HEVC_GUID;
                                let preset = nvenc::NV_ENC_PRESET_HP_GUID;
                                // let preset = nvenc::NV_ENC_PRESET_DEFAULT_GUID;
                                let format = nvenc::BufferFormat::NV12;

                                let param_builder =
                                    nvenc::InitParamsBuilder::new(encode, width, height)
                                        // .ptd(true)
                                        .preset_guid(preset);

                                let param_builder =
                                    match cfg.max_framerate.as_numerator_denominator() {
                                        Some((num, den)) => param_builder.set_framerate(num, den),
                                        None => param_builder,
                                    };

                                let mut encoder_config =
                                    encoder.get_encode_preset_config(encode, preset)?;
                                encoder_config.set_rate_control_mode(RateControlMode::Vbr);
                                if let Some(bitrate) = opts.bitrate.as_ref() {
                                    encoder_config.set_average_bit_rate(bitrate * 1000);
                                    encoder_config.set_max_bit_rate(bitrate * 1000);
                                }

                                let params =
                                    param_builder.set_encode_config(encoder_config).build()?;

                                match encoder.initialize(&params) {
                                    Ok(()) => Ok(()),
                                    Err(e) => {
                                        tracing::error!(
                                            "failed initializing nvenc with params: {:?}",
                                            params
                                        );
                                        Err(e)
                                    }
                                }?;

                                let input_buffers: Vec<InputBuffer<'lib>> = (0..num_bufs)
                                    .map(|_| {
                                        nvenc::Encoder::alloc_input_buffer(
                                            &encoder, width, height, format,
                                        )
                                    })
                                    .collect::<std::result::Result<Vec<_>, _>>()?;

                                let output_buffers: Vec<_> = (0..num_bufs)
                                    .map(|_| nvenc::Encoder::alloc_output_buffer(&encoder))
                                    .collect::<std::result::Result<Vec<_>, _>>()?;

                                let vram_buffers: Vec<IOBuffer<_, _>> = input_buffers
                                    .into_iter()
                                    .zip(output_buffers)
                                    .map(|(i, o)| IOBuffer {
                                        in_buf: i,
                                        out_buf: o,
                                    })
                                    .collect();

                                let vram_queue = nvenc::Queue::new(vram_buffers);

                                opt_nv_h264_encoder = Some(NvEncoder {
                                    encoder,
                                    h264_parser: h264_parser.clone(),
                                    // annex_b_reader,
                                    vram_queue,
                                    first_timestamp: timestamp,
                                });
                            }
                            None => return Err(Error::NvencLibsNotLoaded),
                        }
                    }
                };

                let my_encoder = match cfg.codec {
                    strand_cam_remote_control::Mp4Codec::H264RawStream => MyEncoder::CopyRawH264 {
                        // metadata,
                        h264_parser,
                    },
                    strand_cam_remote_control::Mp4Codec::H264LessAvc
                    | strand_cam_remote_control::Mp4Codec::H264LessAvcLosslessRgb => {
                        let rgb_encoding = if cfg.codec
                            == strand_cam_remote_control::Mp4Codec::H264LessAvcLosslessRgb
                        {
                            less_avc_wrapper::RgbEncoding::LosslessRgb444
                        } else {
                            less_avc_wrapper::RgbEncoding::YCbCr420
                        };
                        MyEncoder::LessH264(LessEncoderWrapper {
                            encoder: less_avc_wrapper::WrappedLessEncoder::new(rgb_encoding),
                            h264_parser,
                            first_timestamp: timestamp,
                        })
                    }
                    #[cfg_attr(not(feature = "openh264"), expect(unused_variables))]
                    strand_cam_remote_control::Mp4Codec::H264OpenH264(opts) => {
                        #[cfg(feature = "openh264")]
                        {
                            let cfg = openh264::encoder::EncoderConfig::new()
                                .debug(opts.debug())
                                .skip_frames(opts.enable_skip_frame())
                                .rate_control_mode(convert_openh264_rc_mode(
                                    opts.rate_control_mode(),
                                ))
                                .bitrate(openh264::encoder::BitRate::from_bps(opts.bitrate_bps()));

                            MyEncoder::OpenH264(Box::new(OpenH264Encoder {
                                encoder: openh264::encoder::Encoder::with_api_config(
                                    openh264::OpenH264API::from_source(),
                                    cfg,
                                )?,
                                h264_parser,
                                first_timestamp: timestamp,
                                error_if_cropped: opts.error_if_cropped,
                            }))
                        }
                        #[cfg(not(feature = "openh264"))]
                        {
                            // We should never get here.
                            panic!("No Open H264 support at compilation time.");
                        }
                    }
                    #[cfg(feature = "nv-encode")]
                    strand_cam_remote_control::Mp4Codec::H264NvEnc(_) => {
                        let enc = opt_nv_h264_encoder.unwrap();
                        MyEncoder::Nvidia(enc)
                    }
                    #[cfg(not(feature = "nv-encode"))]
                    strand_cam_remote_control::Mp4Codec::H264NvEnc(_) => {
                        return Err(Error::NoNvencCompiledError);
                    }
                };

                let inner = RecordingStateInner {
                    first_timestamp: timestamp,
                    previous_timestamp: timestamp,
                    interval_for_limiting_fps: jiff::SignedDuration::try_from(
                        cfg.max_framerate.interval(),
                    )
                    .unwrap(),
                    trim_width: width,
                    trim_height: height,
                };

                let mut state = RecordingState {
                    mp4_segment: MaybeMp4Writer::Starting(fd),
                    my_encoder,
                    inner: Some(inner),
                };

                // Later frames are trimmed to the size of the first one, so
                // do the same with the first one itself.
                let frame = frame.roi(0, 0, width, height).unwrap();
                write_dynamic_frame(&mut state, &frame, timestamp)?;

                self.inner = Some(WriteState::Recording(Box::new(state)));

                Ok(())
            }
            Some(WriteState::Recording(mut state)) => {
                let frame = if let Some(state_inner) = &mut state.inner {
                    let interval = timestamp.duration_since(state_inner.previous_timestamp);
                    if interval >= state_inner.interval_for_limiting_fps {
                        let frame = frame
                            .roi(0, 0, state_inner.trim_width, state_inner.trim_height)
                            .unwrap();
                        debug!("Saving frame at {}: interval {}", timestamp, interval);

                        state_inner.previous_timestamp = timestamp;
                        Some(frame)
                    } else {
                        debug!(
                            "Not saving frame at {}: interval {} too small",
                            timestamp, interval
                        );
                        None
                    }
                } else {
                    return inconsistent_state_err();
                };
                if let Some(frame) = frame {
                    write_dynamic_frame(&mut state, &frame, timestamp)?;
                }
                self.inner = Some(WriteState::Recording(state));

                Ok(())
            }
            Some(WriteState::Finished) => {
                self.inner = Some(WriteState::Finished);
                Err(Error::FileAlreadyClosed {})
            }

            None => Err(Error::InconsistentState {}),
        }
    }

    /// Finish writing the MP4 file.
    ///
    /// Calling this allows any errors to be caught explicitly. Otherwise,
    /// the MP4 file will be finished when the writer is dropped. In that case,
    /// any errors will result in a panic.
    pub fn finish(&mut self) -> Result<()> {
        let inner = self.inner.take();
        match inner {
            Some(WriteState::Configured(_)) => {
                // no frames written.
                self.inner = Some(WriteState::Finished);
                Ok(())
            }
            Some(WriteState::Recording(mut state)) => {
                match state.my_encoder {
                    MyEncoder::CopyRawH264 { h264_parser: _ } | MyEncoder::LessH264(_) => { /* nothing to do */
                    }
                    // Matched by reference, not moved: the encoder's parser is
                    // still needed below to flush the final held-back frame.
                    #[cfg(feature = "openh264")]
                    MyEncoder::OpenH264(_) => { /* nothing to do */ }
                    #[cfg(not(feature = "nv-encode"))]
                    MyEncoder::NoNvidia(_) => {
                        return Err(Error::NoNvencCompiledError);
                    }
                    #[cfg(feature = "nv-encode")]
                    MyEncoder::Nvidia(ref mut nv_encoder) => {
                        nv_encoder.encoder.end_stream()?;
                        // Now done with all frames, drain the pending data.
                        loop {
                            let sample = match nv_encoder.vram_queue.get_pending() {
                                None => break,
                                Some(iobuf) => {
                                    // scope for locked output buffer
                                    let outbuf = iobuf.out_buf.lock()?;
                                    nv_outbuf_to_sample(outbuf)
                                }
                            };
                            if let Some(state_inner) = state.inner.as_ref() {
                                nv_encoder.inner_save_data(
                                    &mut state.mp4_segment,
                                    sample,
                                    state_inner.trim_width,
                                    state_inner.trim_height,
                                )?;
                            } else {
                                return Err(Error::InconsistentState {});
                            }
                        }
                    }
                }

                // Emission runs one frame behind so each sample's duration can be
                // measured against its successor, which leaves the final frame
                // held back. Write it now -- after the nvenc drain above, which
                // can still produce frames -- and before closing the track.
                let final_sample = match &mut state.my_encoder {
                    MyEncoder::CopyRawH264 { h264_parser } => h264_parser.flush_final(),
                    MyEncoder::LessH264(wrapper) => wrapper.h264_parser.flush_final(),
                    #[cfg(feature = "openh264")]
                    MyEncoder::OpenH264(encoder) => encoder.h264_parser.flush_final(),
                    #[cfg(feature = "nv-encode")]
                    MyEncoder::Nvidia(nv_encoder) => nv_encoder.h264_parser.flush_final(),
                    #[cfg(not(feature = "nv-encode"))]
                    MyEncoder::NoNvidia(_) => None,
                };

                // Read after the flush above, so the final frame is counted.
                let edit_list_trim = match &state.my_encoder {
                    MyEncoder::CopyRawH264 { h264_parser } => h264_parser.edit_list_trim(),
                    MyEncoder::LessH264(wrapper) => wrapper.h264_parser.edit_list_trim(),
                    #[cfg(feature = "openh264")]
                    MyEncoder::OpenH264(encoder) => encoder.h264_parser.edit_list_trim(),
                    #[cfg(feature = "nv-encode")]
                    MyEncoder::Nvidia(nv_encoder) => nv_encoder.h264_parser.edit_list_trim(),
                    #[cfg(not(feature = "nv-encode"))]
                    MyEncoder::NoNvidia(_) => None,
                };

                if let MaybeMp4Writer::Mp4Writer(mut mp4_writer) = state.mp4_segment {
                    if let Some(final_sample) = final_sample {
                        mp4_writer.write_sample(TRACK_ID, &final_sample)?;
                    }
                    // Hide a reordered stream's lead-in, so the track presents
                    // its first frame at time zero.
                    if let Some((media_time, segment_duration)) = edit_list_trim {
                        mp4_writer.set_edit_list(
                            TRACK_ID,
                            vec![mp4::EditListEntry {
                                segment_duration,
                                media_time,
                                // Fixed-point 16.16: exactly 1.0, i.e. play at
                                // normal speed.
                                media_rate: 1,
                                media_rate_fraction: 0,
                            }],
                        )?;
                    }
                    mp4_writer.write_end()?;
                }

                trace!("Finalized video.");
                self.inner = Some(WriteState::Finished);
                Ok(())
            }
            Some(WriteState::Finished) => {
                self.inner = Some(WriteState::Finished);
                Err(Error::FileAlreadyClosed {})
            }
            None => Err(Error::InconsistentState {}),
        }
    }
}

#[cfg(feature = "nv-encode")]
fn nv_outbuf_to_sample(outbuf: dynlink_nvidia_encode::api::LockedOutputBuffer) -> EbspNals {
    let nals = h264_annexb_split(outbuf.mem()).collect();

    EbspNals {
        pts: jiff::SignedDuration::try_from(*outbuf.pts()).unwrap(),
        mp4_sample_start_time: outbuf.output_time_stamp(),
        is_keyframe: outbuf.is_keyframe(),
        nals,
    }
}

impl<T> Drop for Mp4Writer<'_, T>
where
    T: std::io::Write + std::io::Seek,
{
    fn drop(&mut self) {
        match &self.inner {
            // Happy path when .finish() already called.
            Some(WriteState::Finished) => {}
            // Error happened in self.write().
            None => {}
            // When .finished() not already called.
            Some(_) if !std::thread::panicking() => {
                // We are being dropping, so finish the file.
                self.finish().unwrap()
            }
            // We are being dropped, but we are unwinding, so just leave
            // the file as-is. (Should we even truncate it?)
            Some(_) => {}
        }
    }
}

fn write_dynamic_frame<T>(
    state: &mut RecordingState<'_, T>,
    raw_frame: &DynamicFrame,
    timestamp: jiff::Timestamp,
) -> Result<()>
where
    T: std::io::Write + std::io::Seek,
{
    match (&mut state.my_encoder, &state.inner) {
        (MyEncoder::CopyRawH264 { h264_parser: _ }, _) => {
            return Err(Error::RawH264CopyCannotEncodeFrame {});
        }
        (MyEncoder::LessH264(encoder), Some(state_inner)) => {
            let nals = encoder.encoder.encode_dynamic_to_nal_units(raw_frame)?;

            let is_keyframe = true;

            let pts = timestamp - encoder.first_timestamp;
            let mp4_sample_start_time = dur2raw(&pts.try_into().unwrap());

            let sample = EbspNals {
                pts,
                mp4_sample_start_time,
                is_keyframe,
                nals,
            };

            encoder.inner_save_data(
                &mut state.mp4_segment,
                sample,
                state_inner.trim_width,
                state_inner.trim_height,
            )?;
        }
        #[cfg(feature = "openh264")]
        (MyEncoder::OpenH264(encoder), Some(state_inner)) => {
            // todo: bitrate, keyframes, timestamp check and duration finding.

            // OpenH264 encodes 4:2:0, which cannot store an odd width or
            // height. It drops the last column or row of such a frame.
            let (width, height) = (raw_frame.width(), raw_frame.height());
            if encoder.error_if_cropped && (width % 2 == 1 || height % 2 == 1) {
                return Err(Error::OpenH264WouldCrop { width, height });
            }

            let y4m =
                y4m_writer::encode_y4m_dynamic_frame(raw_frame, y4m::Colorspace::C420paldv, None)?;

            let encoded = encoder.encoder.encode(&YUVData::from(y4m)).unwrap();

            use openh264::encoder::FrameType;
            let is_keyframe =
                (encoded.frame_type() == FrameType::IDR) | (encoded.frame_type() == FrameType::I);

            // todo: preallocate and keep buffer available by using write_vec
            let annex_b_data = encoded.to_vec();

            let nals = h264_annexb_split(&annex_b_data).collect();

            let pts = timestamp - encoder.first_timestamp;
            let mp4_sample_start_time = dur2raw(&pts.try_into().unwrap());

            let sample = EbspNals {
                pts,
                mp4_sample_start_time,
                is_keyframe,
                nals,
            };

            encoder.inner_save_data(
                &mut state.mp4_segment,
                sample,
                state_inner.trim_width,
                state_inner.trim_height,
            )?;
        }
        #[cfg(not(feature = "nv-encode"))]
        (MyEncoder::NoNvidia(_), Some(_)) => {
            return Err(Error::NoNvencCompiledError);
        }
        #[cfg(feature = "nv-encode")]
        (MyEncoder::Nvidia(nv_encoder), Some(state_inner)) => {
            let vram_buf: &mut IOBuffer<_, _> = match nv_encoder.vram_queue.get_available() {
                Some(iobuf) => iobuf,
                None => {
                    let sample = {
                        let iobuf = nv_encoder.vram_queue.get_pending().expect("get pending");
                        // scope for locked output buffer
                        let outbuf = iobuf.out_buf.lock()?;
                        nv_outbuf_to_sample(outbuf)
                    };
                    nv_encoder.inner_save_data(
                        &mut state.mp4_segment,
                        sample,
                        state_inner.trim_width,
                        state_inner.trim_height,
                    )?;
                    nv_encoder
                        .vram_queue
                        .get_available()
                        .expect("get available")
                }
            };

            // Now we have an "available" buffer in the encoder.

            let pitch = {
                // Scope for locked input buffer.
                let mut inbuf = vram_buf.in_buf.lock()?;
                let dest_stride = inbuf.pitch();

                #[expect(deprecated, reason = "the encoder lays out its input buffer as NV12")]
                let mut dest = ImageRefMut::<pixel_format::NV12>::new(
                    raw_frame.width(),
                    raw_frame.height(),
                    dest_stride,
                    inbuf.mem_mut(),
                )
                .unwrap();

                raw_frame.into_pixel_format_dest(&mut dest)?;
                // Now vram_buf.in_buf has the nv12 encoded data.
                dest_stride
            };

            let elapsed = timestamp.duration_since(state_inner.first_timestamp);
            let pts: std::time::Duration = elapsed.try_into().unwrap();

            nv_encoder
                .encoder
                .encode_picture(&vram_buf.in_buf, &vram_buf.out_buf, pitch, pts)?;
        }
        (_encoder, None) => {
            return inconsistent_state_err();
        }
    }
    Ok(())
}

enum WriteState<'lib, T>
where
    T: std::io::Write + std::io::Seek,
{
    Configured(Box<(T, Mp4RecordingConfig, H264Parser)>),
    Recording(Box<RecordingState<'lib, T>>),
    Finished,
}

struct RecordingState<'lib, T>
where
    T: std::io::Write + std::io::Seek,
{
    mp4_segment: MaybeMp4Writer<T>,
    my_encoder: MyEncoder<'lib>,
    inner: Option<RecordingStateInner>,
}

struct RecordingStateInner {
    #[cfg_attr(not(feature = "nv-encode"), expect(unused))]
    first_timestamp: jiff::Timestamp,
    previous_timestamp: jiff::Timestamp,
    /// limits the maximum framerate
    interval_for_limiting_fps: jiff::SignedDuration,
    trim_width: u32,
    trim_height: u32,
}

struct LessEncoderWrapper {
    encoder: less_avc_wrapper::WrappedLessEncoder,
    h264_parser: H264Parser,
    first_timestamp: jiff::Timestamp,
}

impl LessEncoderWrapper {
    fn compute_local_timestamp(&self, sample: &EbspNals) -> jiff::Timestamp {
        self.first_timestamp + sample.pts
    }
    fn inner_save_data<T>(
        &mut self,
        mp4_segment: &mut MaybeMp4Writer<T>,
        sample: EbspNals,
        trim_width: u32,
        trim_height: u32,
    ) -> Result<()>
    where
        T: std::io::Write + std::io::Seek,
    {
        let local_timestamp = self.compute_local_timestamp(&sample);
        self.h264_parser
            .push_nals(sample, Some(local_timestamp), None, 0);
        let sps = self.h264_parser.sps().unwrap();
        let pps = self.h264_parser.pps().unwrap();

        let mut mp4_writer = match std::mem::replace(mp4_segment, MaybeMp4Writer::Nothing) {
            MaybeMp4Writer::Mp4Writer(mp4_writer) => mp4_writer,
            MaybeMp4Writer::Starting(fd) => {
                start_mp4_writer(fd, sps, pps, trim_width, trim_height)?
            }
            MaybeMp4Writer::Nothing => {
                panic!("inconsistent state");
            }
        };

        // `None` until the previous frame is ready; emission runs one frame behind
        // so each duration can be measured against the following frame. The last
        // frame is emitted by `Mp4Writer::finish`.
        if let Some(avcc_sample) = self.h264_parser.avcc_sample()
            && let Err(e) = mp4_writer.write_sample(TRACK_ID, &avcc_sample)
        {
            self.h264_parser.note_write_failed();
            *mp4_segment = MaybeMp4Writer::Mp4Writer(mp4_writer);
            return Err(e.into());
        }

        *mp4_segment = MaybeMp4Writer::Mp4Writer(mp4_writer);

        Ok(())
    }
}

#[cfg(feature = "nv-encode")]
struct NvEncoder<'lib> {
    encoder: Rc<nvenc::Encoder<'lib>>,
    h264_parser: H264Parser,
    vram_queue: nvenc::Queue<IOBuffer<InputBuffer<'lib>, OutputBuffer<'lib>>>,
    first_timestamp: jiff::Timestamp,
}

#[cfg(feature = "nv-encode")]
impl NvEncoder<'_> {
    fn compute_local_timestamp(&self, sample: &EbspNals) -> jiff::Timestamp {
        self.first_timestamp + sample.pts
    }
    fn inner_save_data<T>(
        &mut self,
        mp4_segment: &mut MaybeMp4Writer<T>,
        sample: EbspNals,
        trim_width: u32,
        trim_height: u32,
    ) -> Result<()>
    where
        T: std::io::Write + std::io::Seek,
    {
        let local_timestamp = self.compute_local_timestamp(&sample);
        self.h264_parser
            .push_nals(sample, Some(local_timestamp), None, 0);
        let mut mp4_writer = match std::mem::replace(mp4_segment, MaybeMp4Writer::Nothing) {
            MaybeMp4Writer::Mp4Writer(mp4_writer) => mp4_writer,
            MaybeMp4Writer::Starting(fd) => {
                let sps = self.h264_parser.sps().unwrap();
                let pps = self.h264_parser.pps().unwrap();
                start_mp4_writer(fd, sps, pps, trim_width, trim_height)?
            }
            MaybeMp4Writer::Nothing => {
                panic!("inconsistent state");
            }
        };

        // `None` until the previous frame is ready; emission runs one frame behind
        // so each duration can be measured against the following frame. The last
        // frame is emitted by `Mp4Writer::finish`.
        if let Some(avcc_sample) = self.h264_parser.avcc_sample()
            && let Err(e) = mp4_writer.write_sample(TRACK_ID, &avcc_sample)
        {
            self.h264_parser.note_write_failed();
            *mp4_segment = MaybeMp4Writer::Mp4Writer(mp4_writer);
            return Err(e.into());
        }

        *mp4_segment = MaybeMp4Writer::Mp4Writer(mp4_writer);

        Ok(())
    }
}

fn start_mp4_writer<T>(
    fd: T,
    sps: &[u8],
    pps: &[u8],
    trim_width: u32,
    trim_height: u32,
) -> Result<mp4::Mp4Writer<T>>
where
    T: std::io::Write + std::io::Seek,
{
    let mp4_config = mp4::Mp4Config {
        major_brand: str::parse("isom").unwrap(),
        minor_version: 512,
        compatible_brands: vec![str::parse("isom").unwrap()],
        // This is `movie_timescale`, the number of
        // time units that pass in one second.
        timescale: MOVIE_TIMESCALE,
    };

    let mut mp4_writer = mp4::Mp4Writer::write_start(fd, &mp4_config)?;

    let media_conf = mp4::MediaConfig::AvcConfig(mp4::AvcConfig {
        width: trim_width.try_into().unwrap(),
        height: trim_height.try_into().unwrap(),
        seq_param_set: sps.to_vec(),
        pic_param_set: pps.to_vec(),
    });

    let track_conf = mp4::TrackConfig {
        track_type: mp4::TrackType::Video,
        timescale: MOVIE_TIMESCALE,
        language: String::from("eng"),
        media_conf,
    };

    mp4_writer.add_track(&track_conf)?;
    Ok(mp4_writer)
}

#[cfg(feature = "openh264")]
struct OpenH264Encoder {
    encoder: openh264::encoder::Encoder,
    h264_parser: H264Parser,
    first_timestamp: jiff::Timestamp,
    /// See `OpenH264Options::error_if_cropped`.
    error_if_cropped: bool,
}

#[cfg(feature = "openh264")]
impl OpenH264Encoder {
    fn compute_local_timestamp(&self, sample: &EbspNals) -> jiff::Timestamp {
        self.first_timestamp + sample.pts
    }
    fn inner_save_data<T>(
        &mut self,
        mp4_segment: &mut MaybeMp4Writer<T>,
        sample: EbspNals,
        trim_width: u32,
        trim_height: u32,
    ) -> Result<()>
    where
        T: std::io::Write + std::io::Seek,
    {
        let local_timestamp = self.compute_local_timestamp(&sample);
        self.h264_parser
            .push_nals(sample, Some(local_timestamp), None, 0);
        let sps = self.h264_parser.sps().unwrap();
        let pps = self.h264_parser.pps().unwrap();

        let mut mp4_writer = match std::mem::replace(mp4_segment, MaybeMp4Writer::Nothing) {
            MaybeMp4Writer::Mp4Writer(mp4_writer) => mp4_writer,
            MaybeMp4Writer::Starting(fd) => {
                start_mp4_writer(fd, sps, pps, trim_width, trim_height)?
            }
            MaybeMp4Writer::Nothing => {
                panic!("inconsistent state");
            }
        };

        // `None` until the previous frame is ready; emission runs one frame behind
        // so each duration can be measured against the following frame. The last
        // frame is emitted by `Mp4Writer::finish`.
        if let Some(avcc_sample) = self.h264_parser.avcc_sample()
            && let Err(e) = mp4_writer.write_sample(TRACK_ID, &avcc_sample)
        {
            self.h264_parser.note_write_failed();
            *mp4_segment = MaybeMp4Writer::Mp4Writer(mp4_writer);
            return Err(e.into());
        }

        *mp4_segment = MaybeMp4Writer::Mp4Writer(mp4_writer);

        Ok(())
    }
}

pub struct IOBuffer<I, O> {
    pub in_buf: I,
    pub out_buf: O,
}

enum MaybeMp4Writer<T>
where
    T: std::io::Write + std::io::Seek,
{
    Nothing,
    Starting(T),
    Mp4Writer(mp4::Mp4Writer<T>),
}

#[derive(Clone)]
struct H264Parser {
    sps: Option<Vec<u8>>,
    pps: Option<Vec<u8>>,
    /// Most recently parsed frame, awaiting the *next* frame's presentation time
    /// so its duration can be measured. See [`H264Parser::avcc_sample`].
    pending: Option<ParsedH264Frame>,
    /// The last duration derived from a pair of frames, used to extrapolate the
    /// final frame's duration, which has no successor to measure against.
    last_derived_duration: Option<u64>,
    /// Total duration of every sample emitted so far, in `MOVIE_TIMESCALE` ticks.
    emitted_ticks: u64,
    /// Earliest presentation time of any sample emitted so far, in
    /// `MOVIE_TIMESCALE` ticks. Non-zero for a reordered stream; see
    /// [`H264Parser::edit_list_trim`].
    min_pts_ticks: Option<i64>,
    /// stores MP4 sample until written
    last_sample: Option<ParsedH264Frame>,
    first_frame_done: bool,
    /// Set when writing a sample failed. No further sample may be handed to the
    /// track after that: `mp4::Mp4TrackWriter::write_sample` is not atomic --  it
    /// counts the sample before the IO that failed and only advances `sample_id`
    /// afterwards -- so its `chunk_samples` and `sample_id` are left inconsistent
    /// and the *next* write panics computing `sample_id - chunk_samples + 1`.
    /// Finishing the file is still fine; only adding to it is not.
    write_failed: bool,
    h264_metadata: Option<H264Metadata>,
}

impl H264Parser {
    /// Create a new [H264Parser].
    fn new(h264_metadata: Option<H264Metadata>) -> Self {
        Self {
            sps: None,
            pps: None,
            pending: None,
            last_derived_duration: None,
            emitted_ticks: 0,
            min_pts_ticks: None,
            last_sample: None,
            first_frame_done: false,
            write_failed: false,
            h264_metadata,
        }
    }
    /// Record that a sample write failed, so no further sample is handed to the
    /// track. See [`H264Parser::write_failed`].
    fn note_write_failed(&mut self) {
        self.write_failed = true;
    }
    fn sps(&self) -> Option<&[u8]> {
        self.sps.as_deref()
    }
    fn pps(&self) -> Option<&[u8]> {
        self.pps.as_deref()
    }

    fn push_nals(
        &mut self,
        nals: EbspNals,
        mut precision_timestamp: Option<jiff::Timestamp>,
        explicit_duration: Option<u64>,
        rendering_offset: i32,
    ) {
        // We assume that sample contains one or more compete NAL units and
        // starts with a NAL unit. Furthermore, we assume the start bytes can
        // only be [0x00, 0x00, 0x00, 0x01]. This is not a real Annex B parser
        // because of these assumptions but rather tuned to the output of
        // less-avc, nvenc and openh264 as we use them.

        let mut all_avcc_nal_units: Vec<u8> = Vec::with_capacity(nals.annex_b_size() + 32);

        if !self.first_frame_done {
            use less_avc::{nal_unit::*, sei::UserDataUnregistered};

            if let Some(h264_metadata) = &self.h264_metadata {
                // Update the `creation_time` field of the metadata with the
                // timestamp of the first frame. This keeps the UTC offset
                // (and so agrees with the time zone name) which the metadata
                // was given: that of the original recording. This file may
                // be written from that later and elsewhere, when converting
                // or repairing, and this computer's time zone is not it.
                let h264_metadata_updated = if let Some(ts) = precision_timestamp {
                    let creation_time = strand_datetime_conversion::with_offset(
                        &ts,
                        h264_metadata.creation_time.offset(),
                    );
                    H264Metadata {
                        creation_time,
                        ..h264_metadata.clone()
                    }
                } else {
                    h264_metadata.clone()
                };

                let msg = serde_json::to_vec(&h264_metadata_updated).unwrap();

                let payload = UserDataUnregistered::new(H264_METADATA_UUID, msg);

                use less_avc::sei::SupplementalEnhancementInformation;
                let rbsp_data =
                    SupplementalEnhancementInformation::UserDataUnregistered(payload).to_rbsp();
                let annex_b_data = NalUnit::new(
                    less_avc::nal_unit::NalRefIdc::Zero,
                    less_avc::nal_unit::NalUnitType::SupplementalEnhancementInformation,
                    rbsp_data,
                )
                .to_annex_b_data();

                const ANNEX_B_START: &[u8] = &[0x00, 0x00, 0x00, 0x01];
                debug_assert_eq!(&annex_b_data[..4], ANNEX_B_START);

                // Don't use the start code from Annex B but do use the raw EBSP
                // NALU.
                all_avcc_nal_units.extend(buf_to_avcc(&annex_b_data[4..]));
            }

            self.first_frame_done = true;
        }

        // Split into Encapsulated Byte Sequence Payload (EBSP) message
        for ebsp_msg in nals.nals.iter() {
            let mut is_this_sps_or_pps = false;
            if !ebsp_msg.is_empty() {
                let code = ebsp_msg[0];
                match code {
                    0x67 => {
                        self.sps = Some(ebsp_msg[..].to_vec());
                        is_this_sps_or_pps = true;
                    }
                    0x68 => {
                        self.pps = Some(ebsp_msg[..].to_vec());
                        is_this_sps_or_pps = true;
                    }
                    _ => {}
                }
                if !is_this_sps_or_pps {
                    // Insert our timeestamp data, but only if we did not write
                    // an SPS or PPS because we do not want to write our
                    // timestamp prior to SPS or PPS.
                    if let Some(ts) = precision_timestamp.take() {
                        let mut rbsp_msg = [0u8; 32];
                        rbsp_msg[0] = 0x06; // code 6 - SEI
                        rbsp_msg[1] = 0x05; // header type: UserDataUnregistered
                        rbsp_msg[2] = 28; // size
                        timestamp_to_sei_payload(ts, &mut rbsp_msg[3..31]);
                        rbsp_msg[31] = 0x80; // rbsp_trailing_bits

                        // Create new NAL unit for precision timestamp. In
                        // theory we should ensure that this does not have start
                        // code bytes and thus we should convert from RBSP to
                        // EBSP. However, the standard ensures that there is no
                        // need for encoding and thus the RBSP is the EBSP for
                        // this case.
                        let ebsp_msg = rbsp_msg;
                        all_avcc_nal_units.extend(buf_to_avcc(&ebsp_msg[..]));
                    }
                }
                all_avcc_nal_units.extend(buf_to_avcc(ebsp_msg));
            }
        }

        if self
            .last_sample
            .replace(ParsedH264Frame {
                mp4_sample_start_time: nals.mp4_sample_start_time,
                is_keyframe: nals.is_keyframe,
                avcc_buf: all_avcc_nal_units,
                explicit_duration,
                rendering_offset,
            })
            .is_some()
        {
            eprintln!("unused NAL unit");
        };
    }

    /// Take the next MP4 sample that is ready to be written, if any.
    ///
    /// A sample's duration is the interval to the frame *after* it, so emission
    /// runs one frame behind the parser: the frame just pushed is held in
    /// `pending` and only becomes writable once its successor arrives. This
    /// returns `None` for the first frame of a recording for that reason.
    /// [`Self::flush_final`] emits the frame still held at the end.
    ///
    /// Deriving the duration from the *preceding* frame instead, as this used to,
    /// gave the first sample a duration of 0 and every later sample the interval
    /// that came before it -- so the first two samples shared a presentation
    /// time, every frame was presented one interval early, and the track came out
    /// one interval short.
    fn avcc_sample(&mut self) -> Option<mp4::Mp4Sample> {
        let incoming = self.last_sample.take();
        let next_start = incoming.as_ref().map(|f| f.mp4_sample_start_time);
        let ready = std::mem::replace(&mut self.pending, incoming);

        let explicit_duration = ready.as_ref().and_then(|f| f.explicit_duration);
        let mut sample = ready.map(parsed_to_mp4_sample);
        if let Some(ref mut s) = sample {
            match explicit_duration {
                // Timing passed through from a source file: use the sample's own
                // duration (stts) directly, nothing to measure. The composition
                // offset (ctts) is already set on the sample, so reordered streams
                // stay correct. Emission still runs one frame behind, so samples
                // reach the writer in the same order either way.
                Some(dur) => {
                    s.duration = dur.try_into().unwrap();
                }
                // Otherwise measure the interval to the frame that follows.
                None => {
                    if let Some(next_start) = next_start {
                        let dur = next_start.saturating_sub(s.start_time);
                        s.duration = dur.try_into().unwrap();
                        self.last_derived_duration = Some(s.duration as u64);
                    }
                }
            }
            self.account_emitted(s);
        }
        // Note: as far as I can tell, as of version 0.13.0, the mp4 crate does not
        // use `start_time` for writing the sample. (So we have gone to the trouble
        // of ensuring it has a good PTS value but it is ignored.)
        sample
    }

    /// Emit the frame still held back by [`Self::avcc_sample`]'s one-frame delay.
    ///
    /// Its duration cannot be measured -- there is no following frame to measure
    /// against -- so the most recent interval is reused as the best available
    /// estimate. A single-frame recording has no interval at all and falls back
    /// to zero.
    ///
    /// Yields nothing once a sample write has failed: the track cannot take
    /// another sample then, and dropping one frame is the right trade for still
    /// being able to close the file.
    fn flush_final(&mut self) -> Option<mp4::Mp4Sample> {
        if self.write_failed {
            return None;
        }
        let ready = self.pending.take();
        let explicit_duration = ready.as_ref().and_then(|f| f.explicit_duration);
        let mut sample = ready.map(parsed_to_mp4_sample);
        if let Some(ref mut s) = sample {
            s.duration = match explicit_duration {
                Some(dur) => dur.try_into().unwrap(),
                None => self.last_derived_duration.unwrap_or(0).try_into().unwrap(),
            };
            self.account_emitted(s);
        }
        sample
    }

    /// Accumulate what is needed to describe the track's presentation timeline:
    /// its total length, and the earliest time any frame is shown.
    fn account_emitted(&mut self, sample: &mp4::Mp4Sample) {
        let pts = self.emitted_ticks as i64 + sample.rendering_offset as i64;
        self.min_pts_ticks = Some(match self.min_pts_ticks {
            Some(min) => min.min(pts),
            None => pts,
        });
        self.emitted_ticks += sample.duration as u64;
    }

    /// The edit list this track needs, as `(media_time, segment_duration)`.
    ///
    /// A reordered stream cannot present its first frame at time zero: a sample
    /// has to be decoded before it is shown, so composition offsets stay
    /// non-negative and the presentation timeline necessarily starts a few frames
    /// into the media. An edit list is how that lead-in is hidden -- `media_time`
    /// says which media time maps to presentation time zero -- and it is what
    /// every encoder emits. Without one, a reordered recording reads back with a
    /// start time equal to its reorder depth.
    ///
    /// `segment_duration` is the whole media duration: every sample is shown for
    /// exactly its own duration, so the presentation timeline is the same length
    /// as the decode timeline, merely offset. (This matches what ffmpeg writes.)
    ///
    /// `None` when presentation already starts at zero, which is every in-order
    /// stream, and `None` after a failed write, when the totals no longer describe
    /// what actually reached the file.
    fn edit_list_trim(&self) -> Option<(std::time::Duration, std::time::Duration)> {
        if self.write_failed {
            return None;
        }
        let min_pts = self.min_pts_ticks?;
        if min_pts <= 0 {
            return None;
        }
        Some((raw2dur(min_pts as u64), raw2dur(self.emitted_ticks)))
    }
}

fn parsed_to_mp4_sample(orig: ParsedH264Frame) -> mp4::Mp4Sample {
    let bytes = orig.avcc_buf.into();

    mp4::Mp4Sample {
        start_time: orig.mp4_sample_start_time,
        duration: 0,
        rendering_offset: orig.rendering_offset,
        is_sync: orig.is_keyframe,
        bytes,
    }
}

/// Encapsulated NAL Units
///
/// Stored neither in AnnexB nor AVCC format, just as buffers of encapsulated
/// bytes. A single MP4 sample can be composed of multiple such H264 NAL units.
struct EbspNals {
    pts: jiff::SignedDuration,
    /// in units of `movie_timescale`
    mp4_sample_start_time: u64,
    is_keyframe: bool,
    nals: Vec<Vec<u8>>,
}

impl EbspNals {
    fn annex_b_size(&self) -> usize {
        let raw_sz: usize = self.nals.iter().map(|x| x.len()).sum();
        raw_sz + 4 * self.nals.len()
    }
}

#[derive(Clone)]
struct ParsedH264Frame {
    /// in units of `movie_timescale`
    mp4_sample_start_time: u64,
    is_keyframe: bool,
    avcc_buf: Vec<u8>,
    /// When `Some`, the exact sample duration (in `movie_timescale` units) to
    /// use, instead of deriving it from consecutive start-time deltas. Used when
    /// passing through timing (stts) from a source file.
    explicit_duration: Option<u64>,
    /// Composition time offset (ctts), in `movie_timescale` units. Non-zero for
    /// reordered (B-frame) streams, where presentation order != decode order.
    rendering_offset: i32,
}

fn buf_to_avcc(nal: &[u8]) -> Vec<u8> {
    let sz: u32 = nal.len().try_into().unwrap();
    let mut result = vec![0u8; nal.len() + 4];
    result[0..4].copy_from_slice(&sz.to_be_bytes());
    result[4..].copy_from_slice(nal);
    result
}

#[cfg(feature = "openh264")]
struct YUVData {
    width: usize,
    height: usize,
    data: Vec<u8>,
    y_stride: usize,
    u_stride: usize,
    v_stride: usize,
}

// fn print_buf(buf: &[u8]) {
//     use sha2::Digest;
//     let digest = sha2::Sha256::digest(&buf);
//     print!("buf: (chk {:x}, len {}) ", digest, buf.len());

//     let blen = buf.len().min(10);
//     for b in &buf[0..blen] {
//         print!("{:x} ", b);
//     }

//     println!("");
// }

// #[cfg(feature = "openh264")]
// impl std::fmt::Debug for YUVData {
//     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::result::Result<(), std::fmt::Error> {
//         use sha2::Digest;
//         let digest = sha2::Sha256::digest(&self.data);
//         write!(
//             f,
//             "YUVData {{ width: {}, height: {}, data: (chk {:x}, len {}) ",
//             self.width,
//             self.height,
//             digest,
//             self.data.len()
//         )?;

//         let blen = self.data.len().min(10);
//         for b in &self.data[0..blen] {
//             write!(f, "{:x} ", b)?;
//         }

//         write!(f, ".. }}")
//     }
// }

#[cfg(feature = "openh264")]
impl From<y4m_writer::Y4MFrame> for YUVData {
    fn from(orig: y4m_writer::Y4MFrame) -> YUVData {
        let width = orig.width.try_into().unwrap();
        let height = orig.height.try_into().unwrap();
        let y_stride = orig.y_stride.try_into().unwrap();
        let u_stride = orig.u_stride();
        let v_stride = orig.v_stride();
        Self {
            width,
            height,
            data: orig.into_data(),
            y_stride,
            u_stride,
            v_stride,
        }
    }
}

#[cfg(feature = "openh264")]
impl YUVData {
    #[inline]
    fn u_start(&self) -> usize {
        self.height * self.y_stride
    }
    #[inline]
    fn v_start(&self) -> usize {
        self.u_start() + self.height / 2 * self.u_stride
    }
    #[inline]
    fn v_end(&self) -> usize {
        self.v_start() + self.height / 2 * self.u_stride
    }
}

#[cfg(feature = "openh264")]
impl openh264::formats::YUVSource for YUVData {
    fn dimensions(&self) -> (usize, usize) {
        (self.width, self.height)
    }
    fn y(&self) -> &[u8] {
        &self.data[0..self.u_start()]
    }
    fn u(&self) -> &[u8] {
        &self.data[self.u_start()..self.v_start()]
    }
    fn v(&self) -> &[u8] {
        &self.data[self.v_start()..self.v_end()]
    }
    fn strides(&self) -> (usize, usize, usize) {
        (self.y_stride, self.u_stride, self.v_stride)
    }
}

fn dur2raw(dur: &std::time::Duration) -> u64 {
    (dur.as_secs_f64() * MOVIE_TIMESCALE as f64).round() as u64
}

/// Inverse of [`dur2raw`]: `MOVIE_TIMESCALE` ticks back to a duration.
fn raw2dur(raw: u64) -> std::time::Duration {
    std::time::Duration::from_nanos((raw as u128 * 1_000_000_000 / MOVIE_TIMESCALE as u128) as u64)
}

/// Convert a (possibly negative) composition time offset into raw
/// `MOVIE_TIMESCALE` units for the `ctts` box.
fn composition_offset_to_raw(offset: jiff::SignedDuration) -> i32 {
    let nanos = offset.as_nanos();
    ((nanos * MOVIE_TIMESCALE as i128) / 1_000_000_000i128) as i32
}

fn timestamp_to_sei_payload(timestamp: jiff::Timestamp, payload: &mut [u8]) {
    assert_eq!(payload.len(), 28);
    let precision_time_stamp: i64 = timestamp.as_microsecond();

    let precision_time_stamp_bytes: [u8; 8] = precision_time_stamp.to_be_bytes();

    payload[0..16].copy_from_slice(b"MISPmicrosectime"); // uuid_iso_iec_11578

    payload[16] = 0x1F; // Time Stamp Status byte from MISB Standard 0603

    // The standard has 0xFF present after every two bytes as "Start Code
    // Emulation Prevention". This means that the raw byte sequence is identical
    // to the encoded byte sequence as there is nothing to encode.
    payload[17..19].copy_from_slice(&precision_time_stamp_bytes[0..2]);
    payload[19] = 0xff;
    payload[20..22].copy_from_slice(&precision_time_stamp_bytes[2..4]);
    payload[22] = 0xff;
    payload[23..25].copy_from_slice(&precision_time_stamp_bytes[4..6]);
    payload[25] = 0xff;
    payload[26..28].copy_from_slice(&precision_time_stamp_bytes[6..8]);
}

#[cfg(feature = "openh264")]
fn convert_openh264_rc_mode(
    orig: strand_cam_remote_control::OpenH264RateControlMode,
) -> openh264::encoder::RateControlMode {
    use openh264::encoder::RateControlMode::*;
    use strand_cam_remote_control::OpenH264RateControlMode as mode;
    match orig {
        mode::Quality => Quality,
        mode::Bitrate => Bitrate,
        mode::Bufferbased => Bufferbased,
        mode::Timestamp => Timestamp,
        mode::Off => Off,
    }
}

struct NalAvccBufIter<'a> {
    cur_buf: &'a [u8],
}

impl<'a> Iterator for NalAvccBufIter<'a> {
    type Item = Result<&'a [u8]>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.cur_buf.is_empty() {
            return None;
        }
        if self.cur_buf.len() < 4 {
            return Some(Err(Error::BadInputData {}));
        }
        let bytes: [u8; 4] = self.cur_buf[0..4].try_into().unwrap();
        let nal_unit_payload_len = usize::try_from(u32::from_be_bytes(bytes)).unwrap();
        let nal_ebsp_bytes = &self.cur_buf[4..4 + nal_unit_payload_len];
        if nal_ebsp_bytes.len() != nal_unit_payload_len {
            return Some(Err(Error::BadInputData {}));
        }
        self.cur_buf = &self.cur_buf[4 + nal_unit_payload_len..];
        Some(Ok(nal_ebsp_bytes))
    }
}

fn iter_avcc_bufs(buf: &[u8]) -> NalAvccBufIter<'_> {
    NalAvccBufIter { cur_buf: buf }
}

/// parse h264 NAL unit and return if it is an IDR frame
fn parse_h264_is_idr_frame(data: &frame_source::H264EncodingVariant) -> Result<bool> {
    use h264_reader::nal::{Nal, RefNal, UnitType};
    use h264_reader::push::NalInterest;
    let mut calls = Vec::new();
    match data {
        frame_source::H264EncodingVariant::Avcc(buf) => {
            let nal_iter = iter_avcc_bufs(buf);
            for nal_ebsp_bytes in nal_iter {
                let nal_ebsp_bytes = nal_ebsp_bytes?;
                let nal = RefNal::new(nal_ebsp_bytes, &[], true);
                let nal_unit_type = nal.header().unwrap().nal_unit_type();
                calls.push(nal_unit_type);
            }
        }
        frame_source::H264EncodingVariant::AnnexB(buf) => {
            use h264_reader::annexb::AnnexBReader;
            let mut reader = AnnexBReader::accumulate(|nal: RefNal<'_>| {
                let nal_unit_type = nal.header().unwrap().nal_unit_type();
                calls.push(nal_unit_type);
                match nal_unit_type {
                    UnitType::SeqParameterSet => NalInterest::Buffer,
                    _ => NalInterest::Ignore,
                }
            });
            reader.push(&buf[..]);
        }
        frame_source::H264EncodingVariant::RawEbsp(nals) => {
            for nal_ebsp_bytes in nals.iter() {
                let nal = RefNal::new(nal_ebsp_bytes, &[], true);
                let nal_unit_type = nal.header().unwrap().nal_unit_type();
                calls.push(nal_unit_type);
            }
        }
    }
    let mut is_keyframe = None;
    for nal_unit_type in calls.into_iter() {
        match nal_unit_type {
            UnitType::SliceLayerWithoutPartitioningIdr => {
                if is_keyframe.is_some() {
                    // cannot have multiple frames
                    return Err(Error::BadInputData {});
                };
                is_keyframe = Some(true);
            }
            UnitType::SliceLayerWithoutPartitioningNonIdr => {
                if is_keyframe.is_some() {
                    // cannot have multiple frames
                    return Err(Error::BadInputData {});
                };
                is_keyframe = Some(false);
            }
            _ => {}
        }
    }
    is_keyframe.ok_or_else(|| Error::BadInputData {})
}

fn inconsistent_state_err<T>() -> Result<T> {
    Err(Error::InconsistentState {})
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::io::{Cursor, Seek, SeekFrom, Write};
    use std::rc::Rc;

    use frame_source::H264EncodingVariant;
    use strand_cam_remote_control::{Mp4Codec, Mp4RecordingConfig};

    use super::Mp4Writer;

    #[derive(Clone, Default)]
    struct FailOnceWriter {
        cursor: Rc<RefCell<Cursor<Vec<u8>>>>,
        fail_next_write: Rc<Cell<bool>>,
    }

    impl Write for FailOnceWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.fail_next_write.replace(false) {
                return Err(std::io::Error::other("injected write failure"));
            }
            self.cursor.borrow_mut().write(buf)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.cursor.borrow_mut().flush()
        }
    }

    impl Seek for FailOnceWriter {
        fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
            self.cursor.borrow_mut().seek(pos)
        }
    }

    #[test]
    fn finish_recovers_after_h264_sample_write_error() {
        let output = FailOnceWriter::default();
        let fail_next_write = output.fail_next_write.clone();
        let output_cursor = output.cursor.clone();
        let config = Mp4RecordingConfig {
            codec: Mp4Codec::H264RawStream,
            max_framerate: Default::default(),
            h264_metadata: None,
        };
        let mut writer = Mp4Writer::new(
            output,
            config,
            #[cfg(feature = "nv-encode")]
            None,
        )
        .unwrap();
        writer.set_first_sps_pps(
            Some(vec![0x67, 0x42, 0xc0, 0x0a]),
            Some(vec![0x68, 0xce, 0x0f, 0xc8]),
        );

        let start = jiff::Timestamp::UNIX_EPOCH;
        writer
            .write_h264_buf(
                &H264EncodingVariant::RawEbsp(vec![vec![0x65, 0x88]]),
                16,
                16,
                start,
                start,
                false,
            )
            .unwrap();

        fail_next_write.set(true);
        let write_error = writer
            .write_h264_buf(
                &H264EncodingVariant::RawEbsp(vec![vec![0x41, 0x9a]]),
                16,
                16,
                start + jiff::SignedDuration::from_secs(1),
                start,
                false,
            )
            .unwrap_err();
        assert!(write_error.to_string().contains("injected write failure"));

        // The point of the test: the failed sample write must not stop the file
        // from being closed out and read back.
        writer.finish().unwrap();
        drop(writer);

        let output = output_cursor.borrow().get_ref().clone();
        let output_len = output.len() as u64;
        let reader = mp4::Mp4Reader::read_header(Cursor::new(output), output_len).unwrap();

        // One sample, not two, and both frames are accounted for.
        //
        // Sample durations are measured against the *following* frame, so
        // emission runs one frame behind: the first `write_h264_buf` queued frame
        // one without writing it, and the second call is what tried to write it
        // -- that is the write the injected failure hit. Frame two was still held
        // back at `finish`, and is dropped rather than written, because
        // `mp4::Mp4TrackWriter::write_sample` cannot take another sample after
        // one has failed (see `H264Parser::write_failed`). Losing the last frame
        // of a recording that already hit a write error is the right trade for
        // still producing a readable file.
        assert_eq!(reader.sample_count(super::TRACK_ID).unwrap(), 1);
    }
}
