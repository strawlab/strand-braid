// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! dynamic linking of CUDA

pub mod api;
mod error;
mod ffi;
pub mod load;

pub use api::{CudaContext, CudaDevice};
pub use error::*;

#[cfg(test)]
mod tests {
    use crate::*;

    #[ignore = "requires CUDA shared library to be present at runtime"]
    #[test]
    fn test_version() -> Result<(), crate::CudaError> {
        let shlib = load::load()?;
        let libcuda = api::init(&shlib)?;
        libcuda.init(0)?;

        let version = libcuda.driver_get_version()?;
        println!("CUDA version {}", version);
        Ok(())
    }
}
