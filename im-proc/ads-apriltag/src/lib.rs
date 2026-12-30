// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: BSD-2-Clause

use std::os::raw::c_char;

use machine_vision_formats::{ImageStride, pixel_format::Mono8};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("AprilTag detector allocation failed")]
    DetectorAllocation,
    #[error("AprilTag supports 0 to 3 correction bits, got {0}")]
    InvalidCorrectionBits(i32),
    #[error("invalid AprilTag Mono8 layout: {width}x{height}, stride {stride}, {len} bytes")]
    InvalidImageLayout {
        width: u32,
        height: u32,
        stride: usize,
        len: usize,
    },
    #[error("AprilTag returned an invalid detection array")]
    InvalidDetectionArray,
}

/// Associates array pointer destroy function to a Zarray.
pub trait ArrayDealloc {
    /// Call `apriltag_x_destroy()` for the correct array type.
    ///
    /// # Safety
    ///
    /// This is unsafe because it take a pointer and destroys it. The caller
    /// must ensure it is a valid pointer.
    unsafe fn array_dealloc(zarray_ptr: *mut apriltag_sys::zarray);
}

/// An array of a single type.
#[repr(transparent)]
pub struct Zarray<'det, T: ArrayDealloc> {
    inner: *mut apriltag_sys::zarray_t,
    marker: std::marker::PhantomData<(&'det Detector, T)>,
}

impl<'det, T: ArrayDealloc> Zarray<'det, T> {
    unsafe fn from_raw(inner: *mut apriltag_sys::zarray_t) -> Result<Self, Error> {
        let array = unsafe { inner.as_ref() }.ok_or(Error::InvalidDetectionArray)?;
        // An empty array may have a null data pointer. A malformed array cannot
        // safely be passed to the C destructor, which walks its entries.
        if array.el_sz != std::mem::size_of::<T>()
            || array.size < 0
            || array.size > array.alloc
            || (array.size > 0 && (array.data.is_null() || !array.data.cast::<T>().is_aligned()))
            || std::alloc::Layout::array::<T>(array.size as usize).is_err()
        {
            return Err(Error::InvalidDetectionArray);
        }
        Ok(Self {
            inner,
            marker: std::marker::PhantomData,
        })
    }

    /// Return the length of the array.
    pub fn len(&self) -> usize {
        // The size was checked in from_raw and the array is immutable.
        unsafe { (*self.inner).size as usize }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Return a slice viewing the array.
    pub fn as_slice(&self) -> &[T] {
        unsafe {
            let ptr = *self.inner;
            if self.is_empty() {
                &[]
            } else {
                std::slice::from_raw_parts(ptr.data as *const T, self.len())
            }
        }
    }
}

impl<T: ArrayDealloc> Drop for Zarray<'_, T> {
    fn drop(&mut self) {
        if !self.inner.is_null() {
            // This calls `apriltag_x_destroy()` for the correct array type.
            unsafe { T::array_dealloc(self.inner) };
            self.inner = std::ptr::null::<apriltag_sys::zarray_t>() as *mut _;
        }
    }
}

// ImageStride is a safe trait, so validate the reported layout against the
// actual slice before passing it to C. AprilTag uses signed int offsets.
fn checked_layout(width: u32, height: u32, stride: usize, len: usize) -> Option<(i32, i32, i32)> {
    // Quad thresholding needs a complete 4x4 tile after 2x decimation
    // and stores coordinates in 15 bits.
    if !(7..=65534).contains(&width) || !(7..=65534).contains(&height) {
        return None;
    }
    let (width, height) = (width as i32, height as i32);
    let stride = i32::try_from(stride).ok()?;
    // The final row need not have padding.
    let required = (height - 1).checked_mul(stride)?.checked_add(width)?;
    (stride >= width && len >= required as usize).then_some((width, height, stride))
}

/// The main type for detecting tags
#[derive(Debug)]
pub struct Detector {
    td: *mut apriltag_sys::apriltag_detector,
    families: Vec<Family>,
}

unsafe impl Send for Detector {}

impl Detector {
    /// Returns an error if the C library returns a null detector.
    pub fn new() -> Result<Self, Error> {
        let td: *mut apriltag_sys::apriltag_detector =
            unsafe { apriltag_sys::apriltag_detector_create() };
        if td.is_null() {
            return Err(Error::DetectorAllocation);
        }
        // Keep preprocessing on a separate decimated image. The C detector
        // can otherwise blur the caller's pixels in place.
        unsafe {
            (*td).quad_decimate = 2.0;
            (*td).quad_sigma = 0.0;
            (*td).refine_edges = true;
            (*td).decode_sharpening = 0.25;
            (*td).debug = false;
        }
        Ok(Self {
            td,
            families: vec![],
        })
    }

    /// Add a tag family.
    ///
    /// The maximum number of bit errors to correct is chosen automatically from
    /// the family (see [`FamilyType::recommended_correction_bits`]). Families
    /// with a large minimum Hamming distance (e.g. tag36h11) keep the upstream
    /// default of 2, while families with a small Hamming distance (e.g.
    /// tag16h5, tag25h9) correct fewer bits to suppress false positives. Use
    /// [`Detector::add_family_bits`] to choose the correction explicitly.
    ///
    /// We take ownership of the family to keep its lifetime.
    pub fn add_family(&mut self, family: Family) {
        let bits = family.family_type().recommended_correction_bits();
        self.register_family(family, bits)
    }

    /// Add a tag family, returning an error for correction counts outside 0..=3.
    pub fn add_family_bits(&mut self, family: Family, bits: i32) -> Result<(), Error> {
        if !(0..=3).contains(&bits) {
            return Err(Error::InvalidCorrectionBits(bits));
        }
        self.register_family(family, bits);
        Ok(())
    }

    fn register_family(&mut self, family: Family, bits: i32) {
        unsafe { apriltag_sys::apriltag_detector_add_family_bits(self.td, family.0, bits) };
        self.families.push(family)
    }

    /// Remove all tag families
    pub fn clear_families(&mut self) {
        unsafe { apriltag_sys::apriltag_detector_clear_families(self.td) };
        self.families.clear()
    }

    /// Detect tags in a borrowed Mono8 image, including an owned
    /// `OImage<Mono8>` or a view. Only the detector is borrowed by the result.
    ///
    /// # Errors
    ///
    /// Returns an error if either dimension is outside 7..=65534 pixels, the stride
    /// or buffer is too short, or pixel offsets do not fit in a C int.
    /// Also rejects a missing or malformed detection array.
    ///
    /// # Lifetimes
    ///
    /// ```compile_fail
    /// use ads_apriltag::Detector;
    /// use machine_vision_formats::{owned::OImage, pixel_format::Mono8};
    /// fn clear(td: &mut Detector, im: &OImage<Mono8>) {
    ///     let detections = td.detect(im);
    ///     td.clear_families();
    ///     drop(detections);
    /// }
    /// ```
    pub fn detect(&mut self, im: &dyn ImageStride<Mono8>) -> Result<Zarray<'_, Detection>, Error> {
        let pixels = im.buffer_ref().data;
        let (width, height, stride) = (im.width(), im.height(), im.stride());
        let len = pixels.len();
        let (width, height, stride) =
            checked_layout(width, height, stride, len).ok_or(Error::InvalidImageLayout {
                width,
                height,
                stride,
                len,
            })?;
        let mut raw = apriltag_sys::image_u8 {
            width,
            height,
            stride,
            buf: pixels.as_ptr().cast_mut(),
        };
        // SAFETY: With the settings fixed in new(), C only reads the original
        // pixels, within the checked rows, and finishes all workers before
        // returning. The result owns the array and borrows the detector's families.
        unsafe { Zarray::from_raw(apriltag_sys::apriltag_detector_detect(self.td, &mut raw)) }
    }
}

impl Drop for Detector {
    fn drop(&mut self) {
        if !self.td.is_null() {
            unsafe { apriltag_sys::apriltag_detector_destroy(self.td) };
            self.td = std::ptr::null::<apriltag_sys::apriltag_detector>() as *mut _;
        }
    }
}

#[repr(transparent)]
#[derive(Debug)]
pub struct Family(*mut apriltag_sys::apriltag_family_t);

unsafe impl Send for Family {}

impl Family {
    /// Create a new detector family for 16h5 tags.
    pub fn new_tag_16h5() -> Self {
        let tf: *mut apriltag_sys::apriltag_family_t = unsafe { apriltag_sys::tag16h5_create() };
        Self(tf)
    }

    /// Create a new detector family for 25h9 tags.
    pub fn new_tag_25h9() -> Self {
        let tf: *mut apriltag_sys::apriltag_family_t = unsafe { apriltag_sys::tag25h9_create() };
        Self(tf)
    }

    /// Create a new detector family for 36h11 tags.
    pub fn new_tag_36h11() -> Self {
        let tf: *mut apriltag_sys::apriltag_family_t = unsafe { apriltag_sys::tag36h11_create() };
        Self(tf)
    }

    /// Create a new detector family for Circle21h7 tags.
    pub fn new_tag_circle_21h7() -> Self {
        let tf: *mut apriltag_sys::apriltag_family_t =
            unsafe { apriltag_sys::tagCircle21h7_create() };
        Self(tf)
    }

    /// Create a new detector family for Circle49h12 tags.
    pub fn new_tag_circle_49h12() -> Self {
        let tf: *mut apriltag_sys::apriltag_family_t =
            unsafe { apriltag_sys::tagCircle49h12_create() };
        Self(tf)
    }

    /// Create a new detector family for Custom48h12 tags.
    pub fn new_tag_custom_48h12() -> Self {
        let tf: *mut apriltag_sys::apriltag_family_t =
            unsafe { apriltag_sys::tagCustom48h12_create() };
        Self(tf)
    }

    /// Create a new detector family for standard 41h12 tags.
    pub fn new_tag_standard_41h12() -> Self {
        let tf: *mut apriltag_sys::apriltag_family_t =
            unsafe { apriltag_sys::tagStandard41h12_create() };
        Self(tf)
    }

    /// Create a new detector family for standard 52h13 tags.
    pub fn new_tag_standard_52h13() -> Self {
        let tf: *mut apriltag_sys::apriltag_family_t =
            unsafe { apriltag_sys::tagStandard52h13_create() };
        Self(tf)
    }

    pub fn family_type(&self) -> FamilyType {
        let name = unsafe { (*self.0).name };
        FamilyType::from_name(name)
    }
}

impl Drop for Family {
    fn drop(&mut self) {
        if !self.0.is_null() {
            use FamilyType::*;
            match self.family_type() {
                Family16H5 => unsafe { apriltag_sys::tag16h5_destroy(self.0) },
                Family25H9 => unsafe { apriltag_sys::tag25h9_destroy(self.0) },
                Family36H11 => unsafe { apriltag_sys::tag36h11_destroy(self.0) },
                FamilyCircle21h7 => unsafe { apriltag_sys::tagCircle21h7_destroy(self.0) },
                FamilyCircle49H12 => unsafe { apriltag_sys::tagCircle49h12_destroy(self.0) },
                FamilyCustom48h12 => unsafe { apriltag_sys::tagCustom48h12_destroy(self.0) },
                Family41H12 => unsafe { apriltag_sys::tagStandard41h12_destroy(self.0) },
                Family52H13 => unsafe { apriltag_sys::tagStandard52h13_destroy(self.0) },
            }
            self.0 = std::ptr::null::<apriltag_sys::apriltag_family_t>() as *mut _;
        }
    }
}

#[derive(Debug)]
pub enum FamilyType {
    Family16H5,
    Family25H9,
    Family36H11,
    FamilyCircle21h7,
    FamilyCircle49H12,
    FamilyCustom48h12,
    Family41H12,
    Family52H13,
}

impl FamilyType {
    fn from_name(name: *mut c_char) -> Self {
        let slice = unsafe { std::ffi::CStr::from_ptr(name) };

        use FamilyType::*;
        match slice.to_bytes() {
            b"tag16h5" => Family16H5,
            b"tag25h9" => Family25H9,
            b"tag36h11" => Family36H11,
            b"tagCircle21h7" => FamilyCircle21h7,
            b"tagCircle49h12" => FamilyCircle49H12,
            b"tagCustom48h12" => FamilyCustom48h12,
            b"tagStandard41h12" => Family41H12,
            b"tagStandard52h13" => Family52H13,
            other => match std::str::from_utf8(other) {
                Ok(name) => panic!("unknown tag: {}", name),
                Err(_) => panic!("unknown non-utf8 tag: {:?}", other),
            },
        }
    }

    pub fn to_str(&self) -> &str {
        use FamilyType::*;
        match self {
            Family16H5 => "tag16h5",
            Family25H9 => "tag25h9",
            Family36H11 => "tag36h11",
            FamilyCircle21h7 => "tagCircle21h7",
            FamilyCircle49H12 => "tagCircle49h12",
            FamilyCustom48h12 => "tagCustom48h12",
            Family41H12 => "tagStandard41h12",
            Family52H13 => "tagStandard52h13",
        }
    }

    /// Recommended maximum number of erroneous bits to correct when detecting
    /// this family.
    ///
    /// When matching an observed code against the known tags, the detector may
    /// "correct" up to this many flipped bits. Allowing corrections extends the
    /// usable detection range but also raises the false-positive rate, because
    /// every correctable bit enlarges the set of bit patterns that decode to a
    /// valid tag. A family tolerates corrections only in proportion to its
    /// minimum Hamming distance — the trailing `hN` in the family name.
    ///
    /// Families with a large Hamming distance (tag36h11 and friends) tolerate
    /// the upstream default of 2. The low-distance families (tag16h5, tag25h9,
    /// tagCircle21h7) produce many false positives at that setting, so we
    /// correct fewer bits — this is also why tag36h11 is the recommended
    /// default family.
    pub fn recommended_correction_bits(&self) -> i32 {
        use FamilyType::*;
        match self {
            // Low Hamming distance: correcting bits yields many false
            // positives, so require (near-)exact code matches.
            Family16H5 => 0,
            Family25H9 => 0,
            FamilyCircle21h7 => 1,
            // High Hamming distance: the upstream default of 2 is safe.
            Family36H11 | Family41H12 | FamilyCircle49H12 | FamilyCustom48h12 | Family52H13 => 2,
        }
    }
}

#[repr(transparent)]
pub struct Detection(*mut apriltag_sys::apriltag_detection_t);

impl Detection {
    pub fn id(&self) -> i32 {
        unsafe { (*self.0).id }
    }
    pub fn family_type(&self) -> FamilyType {
        let fam_ptr = unsafe { (*self.0).family };
        let name = unsafe { (*fam_ptr).name };
        FamilyType::from_name(name)
    }
    pub fn hamming(&self) -> i32 {
        unsafe { (*self.0).hamming }
    }
    pub fn decision_margin(&self) -> f32 {
        unsafe { (*self.0).decision_margin }
    }
    pub fn h(&self) -> &[f64] {
        unsafe { std::slice::from_raw_parts((*(*self.0).H).data, 9) }
    }
    pub fn center(&self) -> &[f64; 2] {
        unsafe { &(*self.0).c }
    }
}

impl std::fmt::Debug for Detection {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Detection")
            .field("id", &self.id())
            .field("hamming", &self.hamming())
            .field("decision_margin", &self.decision_margin())
            .field("center", &self.center())
            .field("h", &self.h())
            .finish_non_exhaustive()
    }
}

impl ArrayDealloc for Detection {
    unsafe fn array_dealloc(zarray_ptr: *mut apriltag_sys::zarray) {
        unsafe {
            apriltag_sys::apriltag_detections_destroy(zarray_ptr);
        }
    }
}

#[cfg(test)]
mod test {
    use crate::*;

    #[test]
    fn missing_detection_array() {
        assert!(matches!(
            unsafe { Zarray::<Detection>::from_raw(std::ptr::null_mut()) },
            Err(Error::InvalidDetectionArray)
        ));
    }

    #[test]
    fn image_layout() {
        assert_eq!(
            checked_layout(65534, 7, 65534, 65534 * 7),
            Some((65534, 7, 65534))
        );
        assert_eq!(checked_layout(7, 7, 8, 55), Some((7, 7, 8)));
        assert_eq!(checked_layout(7, 7, 8, 54), None);
        assert_eq!(checked_layout(7, 7, 6, 55), None);
        assert_eq!(checked_layout(6, 7, 8, 55), None);
        assert_eq!(checked_layout(7, 65535, 8, usize::MAX), None);
        assert_eq!(checked_layout(7, 7, i32::MAX as usize, usize::MAX), None);
        assert_eq!(checked_layout(7, 7, usize::MAX, usize::MAX), None);
    }

    #[test]
    fn family_types() {
        let f = Family::new_tag_16h5();
        let ft = f.family_type();
        let s = ft.to_str();
        assert_eq!(s, "tag16h5");

        let f = Family::new_tag_25h9();
        let ft = f.family_type();
        let s = ft.to_str();
        assert_eq!(s, "tag25h9");

        let f = Family::new_tag_36h11();
        let ft = f.family_type();
        let s = ft.to_str();
        assert_eq!(s, "tag36h11");

        let f = Family::new_tag_circle_21h7();
        let ft = f.family_type();
        let s = ft.to_str();
        assert_eq!(s, "tagCircle21h7");

        let f = Family::new_tag_circle_49h12();
        let ft = f.family_type();
        let s = ft.to_str();
        assert_eq!(s, "tagCircle49h12");

        let f = Family::new_tag_custom_48h12();
        let ft = f.family_type();
        let s = ft.to_str();
        assert_eq!(s, "tagCustom48h12");

        let f = Family::new_tag_standard_41h12();
        let ft = f.family_type();
        let s = ft.to_str();
        assert_eq!(s, "tagStandard41h12");

        let f = Family::new_tag_standard_52h13();
        let ft = f.family_type();
        let s = ft.to_str();
        assert_eq!(s, "tagStandard52h13");
    }

    #[test]
    fn invalid_correction_bits() -> Result<(), Error> {
        let mut detector = Detector::new()?;
        for bits in [-1, 4] {
            let family = Family::new_tag_16h5();
            assert!(
                matches!(detector.add_family_bits(family, bits), Err(Error::InvalidCorrectionBits(n)) if n == bits)
            );
        }
        assert!(detector.families.is_empty());
        Ok(())
    }

    #[test]
    fn correction_bits_per_family() {
        use FamilyType::*;
        // The high-Hamming-distance families keep the upstream default of 2.
        assert_eq!(Family36H11.recommended_correction_bits(), 2);
        assert_eq!(Family41H12.recommended_correction_bits(), 2);
        assert_eq!(FamilyCircle49H12.recommended_correction_bits(), 2);
        assert_eq!(FamilyCustom48h12.recommended_correction_bits(), 2);
        assert_eq!(Family52H13.recommended_correction_bits(), 2);
        // The low-Hamming-distance families correct fewer bits to suppress
        // false positives.
        assert_eq!(Family16H5.recommended_correction_bits(), 0);
        assert_eq!(Family25H9.recommended_correction_bits(), 0);
        assert_eq!(FamilyCircle21h7.recommended_correction_bits(), 1);
    }
}
