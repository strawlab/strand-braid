// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::ffi::CStr;

use crate::error::CudaError;
use crate::ffi::*;
use crate::load::SharedLibrary;

macro_rules! api_call {
    ($expr:expr_2021) => {{
        let status = $expr;
        if status != cudaError_enum::CUDA_SUCCESS {
            return Err(CudaError::ErrCode { status });
        }
    }};
}

#[expect(non_snake_case)]
pub struct LibCuda<'lib> {
    cuInit: libloading::Symbol<'lib, unsafe extern "C" fn(::std::os::raw::c_uint) -> CUresult>,
    cuDriverGetVersion:
        libloading::Symbol<'lib, unsafe extern "C" fn(*mut ::std::os::raw::c_int) -> CUresult>,
    cuDeviceGetCount:
        libloading::Symbol<'lib, unsafe extern "C" fn(*mut ::std::os::raw::c_int) -> CUresult>,
    cuDeviceGet: libloading::Symbol<
        'lib,
        unsafe extern "C" fn(*mut CUdevice, ::std::os::raw::c_int) -> CUresult,
    >,
    cuDeviceGetName: libloading::Symbol<
        'lib,
        unsafe extern "C" fn(
            name: *mut ::std::os::raw::c_char,
            ::std::os::raw::c_int,
            CUdevice,
        ) -> CUresult,
    >,
    cuCtxCreate_v2: libloading::Symbol<
        'lib,
        unsafe extern "C" fn(*mut CUcontext, ::std::os::raw::c_uint, CUdevice) -> CUresult,
    >,
}

// The symbols are loaded from the CUDA driver. Each output pointer below
// refers to a local of the declared CUDA type for the duration of the call.
impl LibCuda<'_> {
    pub fn init(&self, flags: u32) -> Result<(), CudaError> {
        api_call!(unsafe { (*self.cuInit)(flags) });
        Ok(())
    }
    pub fn driver_get_version(&self) -> Result<i32, CudaError> {
        let mut value = 0;
        api_call!(unsafe { (*self.cuDriverGetVersion)(&mut value) });
        Ok(value)
    }
    pub fn device_get_count(&self) -> Result<i32, CudaError> {
        let mut value = 0;
        api_call!(unsafe { (*self.cuDeviceGetCount)(&mut value) });
        Ok(value)
    }
    pub fn new_device(&self, i: i32) -> Result<CudaDevice<'_>, CudaError> {
        let mut inner: CUdevice = 0;
        api_call!(unsafe { (*self.cuDeviceGet)(&mut inner, i) });
        Ok(CudaDevice {
            parent: self,
            inner,
        })
    }
}

pub struct CudaDevice<'a> {
    parent: &'a LibCuda<'a>,
    inner: CUdevice,
}

pub struct CudaContext<'a> {
    _parent: &'a LibCuda<'a>,
    inner: CUcontext,
}

impl CudaContext<'_> {
    pub fn as_mut_void_ptr(&mut self) -> *mut std::ffi::c_void {
        self.inner as *mut std::ffi::c_void
    }
}

impl<'a> CudaDevice<'a> {
    pub fn name(&self) -> Result<String, CudaError> {
        let mut buf = [0u8; 256];
        // SAFETY: CUDA receives exactly the writable capacity of this local buffer.
        api_call!(unsafe {
            (*self.parent.cuDeviceGetName)(buf.as_mut_ptr().cast(), buf.len() as i32, self.inner)
        });
        device_name(&buf)
    }
    pub fn into_context(self) -> Result<CudaContext<'a>, CudaError> {
        let mut context: CUcontext = std::ptr::null_mut();
        api_call!(unsafe { (*self.parent.cuCtxCreate_v2)(&mut context, 0, self.inner) });
        Ok(CudaContext {
            _parent: self.parent,
            inner: context,
        })
    }
}

fn device_name(buf: &[u8]) -> Result<String, CudaError> {
    Ok(CStr::from_bytes_until_nul(buf)?.to_str()?.to_owned())
}

macro_rules! get_func {
    ($lib:expr_2021, $name:expr_2021) => {{
        unsafe { $lib.library.get($name) }.map_err(|source| CudaError::NameFFIError {
            name: String::from_utf8_lossy($name).to_string(),
            source,
        })?
    }};
}

pub fn init(library: &SharedLibrary) -> Result<LibCuda<'_>, CudaError> {
    let lib_cuda = LibCuda {
        cuInit: get_func!(library, b"cuInit\0"),
        cuDriverGetVersion: get_func!(library, b"cuDriverGetVersion\0"),
        cuDeviceGetCount: get_func!(library, b"cuDeviceGetCount\0"),
        cuDeviceGet: get_func!(library, b"cuDeviceGet\0"),
        cuDeviceGetName: get_func!(library, b"cuDeviceGetName\0"),
        cuCtxCreate_v2: get_func!(library, b"cuCtxCreate_v2\0"),
    };

    Ok(lib_cuda)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_device_name() -> Result<(), crate::CudaError> {
        assert_eq!(device_name(b"GPU\0unused")?, "GPU");
        assert_eq!(device_name(b"GPU\0")?, "GPU");
        assert!(matches!(
            device_name(b"GPU"),
            Err(CudaError::UnterminatedName(_))
        ));
        assert!(matches!(
            device_name(b"\xff\0"),
            Err(CudaError::InvalidName(_))
        ));
        Ok(())
    }
}
