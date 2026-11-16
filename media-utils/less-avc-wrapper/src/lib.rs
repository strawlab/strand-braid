// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

#![deny(unsafe_code)]
use std::io::Write;

use strand_dynamic_frame::DynamicFrame;

use less_avc::ycbcr_image::*;
use machine_vision_formats::{ImageData, Stride, image_ref::ImageRef, pixel_format::RGB8};

/// An H.264 encoding error.
#[derive(thiserror::Error, Debug)]
pub enum Error {
    #[error("LessAVC error: {source}")]
    LessAvcError {
        #[from]
        source: less_avc::Error,
    },
    #[error("convert image error: {source}")]
    ConvertImageError {
        #[from]
        source: convert_image::Error,
    },
    #[error("y4m writer error: {0}")]
    Y4mError(#[from] y4m_writer::Error),
}

type Result<T> = std::result::Result<T, Error>;

fn convert_dynamic_to_y4m(frame: &DynamicFrame) -> Result<y4m_writer::Y4MFrame> {
    let out_colorspace = y4m::Colorspace::C420paldv;
    let forced_block_size = Some(16);
    let y4m = y4m_writer::encode_y4m_dynamic_frame(frame, out_colorspace, forced_block_size)?;
    Ok(y4m)
}

fn gen_y4m_ref(y4m: &y4m_writer::Y4MFrame) -> Result<YCbCrImage<'_>> {
    let width = y4m.width.try_into().unwrap();
    let height = y4m.height.try_into().unwrap();

    let y_plane = DataPlane {
        data: y4m.y_plane_data(),
        stride: y4m.y_stride(),
        bit_depth: less_avc::BitDepth::Depth8,
    };

    let planes = if y4m.is_known_mono_only() {
        Planes::Mono(y_plane)
    } else {
        let u_plane = DataPlane {
            data: y4m.u_plane_data(),
            stride: y4m.u_stride(),
            bit_depth: less_avc::BitDepth::Depth8,
        };
        let v_plane = DataPlane {
            data: y4m.v_plane_data(),
            stride: y4m.v_stride(),
            bit_depth: less_avc::BitDepth::Depth8,
        };
        Planes::YCbCr((y_plane, u_plane, v_plane))
    };
    let im = YCbCrImage {
        planes,
        width,
        height,
    };

    Ok(im)
}

/// How RGB8 frames are stored.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RgbEncoding {
    /// Convert to YCbCr 4:2:0. This is lossy (colour conversion rounds and
    /// chroma is subsampled), but any H.264 decoder can read the result.
    #[default]
    YCbCr420,
    /// Store the RGB values unconverted, as 4:4:4 with the identity colour
    /// matrix. This is lossless, but needs a decoder supporting the High 4:4:4
    /// Predictive profile, such as ffmpeg. openh264, web browsers and most
    /// hardware decoders cannot read it.
    LosslessRgb444,
}

/// Encodes frames of any pixel format to H.264 with less-avc.
///
/// Mono8 frames are stored losslessly as luma only. RGB8 frames are stored as
/// set by [`RgbEncoding`]. All other pixel formats are converted to YCbCr
/// 4:2:0.
#[derive(Default)]
pub struct WrappedLessEncoder {
    inner: Option<less_avc::LessEncoder>,
    rgb_encoding: RgbEncoding,
}

impl WrappedLessEncoder {
    pub fn new(rgb_encoding: RgbEncoding) -> Self {
        Self {
            inner: None,
            rgb_encoding,
        }
    }

    pub fn encode_dynamic_to_nal_units(
        &mut self,
        frame: &strand_dynamic_frame::DynamicFrame,
    ) -> Result<Vec<Vec<u8>>> {
        let rgb_view = match self.rgb_encoding {
            RgbEncoding::LosslessRgb444 => frame.as_static::<RGB8>(),
            RgbEncoding::YCbCr420 => None,
        };
        let (nals, encoder) = match rgb_view.as_ref().map(rgb_image) {
            Some(rgb) => match self.inner.take() {
                None => initial_nals(less_avc::LessEncoder::new_rgb(&rgb)?),
                Some(mut encoder) => {
                    let nal_unit = encoder.encode_rgb(&rgb)?;
                    (vec![nal_unit.to_nal_unit()], encoder)
                }
            },
            None => {
                let y4m = convert_dynamic_to_y4m(frame)?;
                let y4m_ref = gen_y4m_ref(&y4m)?;
                match self.inner.take() {
                    None => initial_nals(less_avc::LessEncoder::new(&y4m_ref)?),
                    Some(mut encoder) => {
                        let nal_unit = encoder.encode(&y4m_ref)?;
                        (vec![nal_unit.to_nal_unit()], encoder)
                    }
                }
            }
        };

        self.inner = Some(encoder);

        Ok(nals)
    }
}

fn initial_nals(
    (nal_units, encoder): (less_avc::nal_unit::InitialNalUnits, less_avc::LessEncoder),
) -> (Vec<Vec<u8>>, less_avc::LessEncoder) {
    let nals = nal_units
        .into_iter()
        .map(|nal_unit| nal_unit.to_nal_unit())
        .collect();
    (nals, encoder)
}

fn rgb_image<'a>(image: &'a ImageRef<'_, RGB8>) -> less_avc::rgb_image::RgbImage<'a> {
    less_avc::rgb_image::RgbImage {
        data: image.image_data(),
        stride: image.stride(),
        width: image.width(),
        height: image.height(),
    }
}

pub struct H264WriterWrapper<W> {
    inner: less_avc::H264Writer<W>,
}

impl<W: Write> H264WriterWrapper<W> {
    pub fn new(wtr: W) -> Result<Self> {
        Ok(Self {
            inner: less_avc::H264Writer::new(wtr)?,
        })
    }

    pub fn write_dynamic(&mut self, frame: &DynamicFrame) -> Result<()> {
        let y4m = convert_dynamic_to_y4m(frame)?;
        let y4m_ref = gen_y4m_ref(&y4m)?;
        self.inner.write(&y4m_ref)?;
        Ok(())
    }
}
