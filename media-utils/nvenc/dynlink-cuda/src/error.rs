// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use thiserror::Error;

#[derive(Error, Debug)]
pub enum CudaError {
    #[error("CUDA device name has no NUL terminator")]
    UnterminatedName(#[from] std::ffi::FromBytesUntilNulError),
    #[error("CUDA device name is not UTF-8: {0}")]
    InvalidName(#[from] std::str::Utf8Error),
    #[error("dynamic library `{lib}` could not be loaded: `{source}`")]
    DynLibLoadError {
        lib: String,
        source: libloading::Error,
    },
    #[error("CUDA returned code `{status}`")]
    ErrCode { status: u32 },
    #[error("Name `{name}` could not be opened: `{source}`")]
    NameFFIError {
        name: String,
        source: libloading::Error,
    },
}
