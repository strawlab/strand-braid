// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use anyhow::Result;

use fastfreeimage::{
    CompareOp, FastImage, FastImageData, FastImageView, MomentState, MutableFastImage,
    MutableFastImageView, PixelType, ripp,
};

trait BackCompat<S> {
    fn all_equal(&self, other: S) -> bool;
}

impl<S, D> BackCompat<S> for MutableFastImageView<'_, D>
where
    D: PixelType + std::fmt::Debug,
    S: FastImage<D = D>,
{
    fn all_equal(&self, other: S) -> bool {
        fastfreeimage::fi_equal(self, other)
    }
}

impl<S, D> BackCompat<S> for FastImageView<'_, D>
where
    D: PixelType + std::fmt::Debug,
    S: FastImage<D = D>,
{
    fn all_equal(&self, other: S) -> bool {
        fastfreeimage::fi_equal(self, other)
    }
}

impl<S, D> BackCompat<S> for FastImageData<D>
where
    D: PixelType + std::fmt::Debug,
    S: FastImage<D = D>,
{
    fn all_equal(&self, other: S) -> bool {
        fastfreeimage::fi_equal(self, other)
    }
}

#[test]
fn test_new_u8() -> Result<()> {
    let w = 5;
    let h = 6;
    let im10 = FastImageData::<u8>::new(w, h, 10)?;
    assert!(im10.pixel_slice(4, 3) == [10]);
    Ok(())
}

#[test]
fn test_my_image_f32() -> Result<()> {
    let w = 6;
    let h = 7;
    let mut im10 = FastImageData::<f32>::new(w, h, 10.0)?;
    println!("im10 {:?}", im10);
    assert!(im10.pixel_slice(4, 3) == [10.0]);

    im10.pixel_slice_mut(6, 5)[0] = 20.0;
    assert!(im10.pixel_slice(6, 5) == [20.0]);
    Ok(())
}

#[test]
fn test_view() -> Result<()> {
    let w = 10;
    let h = 10;
    let mut im10 = FastImageData::<u8>::new(w, h, 0)?;

    // fill array with useful pattern
    for row in 0..h as usize {
        for col in 0..w as usize {
            im10.pixel_slice_mut(row, col)[0] = (row * 10_usize + col) as u8;
        }
    }

    // generate an ROI
    let roi_sz = fastfreeimage::FastImageSize::new(3, 4);
    let roi = fastfreeimage::FastImageRegion::new(fastfreeimage::Point::new(2, 5), roi_sz);

    // check contents of ROI for FastImageView
    {
        let im10_view = fastfreeimage::FastImageView::view_region(&im10, &roi)?;
        assert!(im10_view.pixel_slice(0, 0)[0] == 52);
        assert!(im10_view.pixel_slice(0, 1)[0] == 53);
        assert!(im10_view.pixel_slice(0, 2)[0] == 54);
        assert!(im10_view.pixel_slice(3, 0)[0] == 82);
        assert!(im10_view.pixel_slice(3, 1)[0] == 83);
        assert!(im10_view.pixel_slice(3, 2)[0] == 84);
        assert!(im10_view.size() == roi_sz);
    }

    let value = 123;
    let result_im = FastImageData::<u8>::new(3, 4, value)?;

    {
        // check contents of ROI for MutableFastImageView
        let mut im10_view = fastfreeimage::MutableFastImageView::view_region(&mut im10, &roi)?;
        assert!(im10_view.pixel_slice(0, 0)[0] == 52);
        assert!(im10_view.pixel_slice(0, 1)[0] == 53);
        assert!(im10_view.pixel_slice(0, 2)[0] == 54);
        assert!(im10_view.pixel_slice(3, 0)[0] == 82);
        assert!(im10_view.pixel_slice(3, 1)[0] == 83);
        assert!(im10_view.pixel_slice(3, 2)[0] == 84);
        assert!(im10_view.size() == roi_sz);
        // set contents of ROI
        ripp::set_8u_c1r(value, &mut im10_view, roi_sz)?;
        // check contents of ROI after set
        assert!(im10_view.all_equal(&result_im));
    }

    // check contents of ROI after set
    {
        let im10_view = fastfreeimage::FastImageView::view_region(&im10, &roi)?;
        assert!(im10_view.all_equal(&result_im));
    }
    Ok(())
}

#[test]
fn test_end_of_roi() -> Result<()> {
    let w = 10;
    let h = 10;
    let mut im10 = FastImageData::<u8>::new(w, h, 0)?;

    // fill array with useful pattern
    for row in 0..h as usize {
        for col in 0..w as usize {
            im10.pixel_slice_mut(row, col)[0] = (row * 10_usize + col) as u8;
        }
    }

    // generate an ROI
    let roi_sz = fastfreeimage::FastImageSize::new(3, 4);
    let roi = fastfreeimage::FastImageRegion::new(fastfreeimage::Point::new(7, 6), roi_sz);

    // check contents of ROI for FastImageView
    {
        let im10_view = fastfreeimage::FastImageView::view_region(&im10, &roi)?;
        assert!(im10_view.pixel_slice(0, 0)[0] == 67);
        assert!(im10_view.pixel_slice(0, 1)[0] == 68);
        assert!(im10_view.pixel_slice(0, 2)[0] == 69);
        assert!(im10_view.pixel_slice(3, 0)[0] == 97);
        assert!(im10_view.pixel_slice(3, 1)[0] == 98);
        assert!(im10_view.pixel_slice(3, 2)[0] == 99);
        assert!(im10_view.size() == roi_sz);
    }

    let value = 123;
    let result_im = FastImageData::<u8>::new(3, 4, value)?;

    {
        // check contents of ROI for MutableFastImageView
        let mut im10_view = fastfreeimage::MutableFastImageView::view_region(&mut im10, &roi)?;
        assert!(im10_view.pixel_slice(0, 0)[0] == 67);
        assert!(im10_view.pixel_slice(0, 1)[0] == 68);
        assert!(im10_view.pixel_slice(0, 2)[0] == 69);
        assert!(im10_view.pixel_slice(3, 0)[0] == 97);
        assert!(im10_view.pixel_slice(3, 1)[0] == 98);
        assert!(im10_view.pixel_slice(3, 2)[0] == 99);
        assert!(im10_view.size() == roi_sz);
        // set contents of ROI
        ripp::set_8u_c1r(value, &mut im10_view, roi_sz)?;
        // check contents of ROI after set
        assert!(im10_view.all_equal(&result_im));
    }

    // check contents of ROI after set
    {
        let im10_view = fastfreeimage::FastImageView::view_region(&im10, &roi)?;
        assert!(im10_view.all_equal(&result_im));
    }
    Ok(())
}

#[test]
fn test_mask() -> Result<()> {
    let mut im_dest = FastImageData::<u8>::new(3, 4, 123)?;
    let size = im_dest.size();

    {
        let im123 = FastImageData::<u8>::new(3, 4, 123)?;

        let im0 = FastImageData::<u8>::new(3, 4, 0)?;
        ripp::set_8u_c1mr(22, &mut im_dest, size, &im0)?;
        assert!(im_dest.all_equal(&im123));
    }

    {
        let im1 = FastImageData::<u8>::new(3, 4, 0xFF)?;
        let im22 = FastImageData::<u8>::new(3, 4, 22)?;
        ripp::set_8u_c1mr(22, &mut im_dest, size, &im1)?;
        assert!(im_dest.all_equal(&im22));
    }
    Ok(())
}

#[test]
fn test_sub() -> Result<()> {
    let w = 5;
    let h = 6;
    let im10 = FastImageData::<u8>::new(w, h, 10)?;
    let im9 = FastImageData::<u8>::new(w, h, 9)?;
    let im1 = FastImageData::<u8>::new(w, h, 1)?;
    let im0 = FastImageData::<u8>::new(w, h, 0)?;

    let mut im_dest = FastImageData::<u8>::new(w, h, 0)?;

    let size = im_dest.size();

    println!("im10 {:?}", im10);
    println!("im9 {:?}", im9);

    ripp::sub_8u_c1rsfs(&im9, &im10, &mut im_dest, size, 0)?;
    println!("im_dest {:?}", im_dest);
    println!("im1 {:?}", im1);
    assert!(im_dest.all_equal(&im1));

    ripp::sub_8u_c1rsfs(&im10, &im9, &mut im_dest, size, 0)?;
    println!("im_dest {:?}", im_dest);
    println!("im1 {:?}", im1);
    assert!(im_dest.all_equal(&im0));

    let im9_view = FastImageView::view(&im9);
    let im10_view = FastImageView::view(&im10);
    let mut im_dest_view = MutableFastImageView::view(&mut im_dest);

    ripp::sub_8u_c1rsfs(&im9_view, &im10_view, &mut im_dest_view, size, 0)?;
    println!("im_dest {:?}", im_dest_view);
    println!("im1 {:?}", im1);
    assert!(im_dest_view.all_equal(im1));
    Ok(())
}

#[cfg(test)]
trait Display {
    fn display(&self) -> String;
}

#[cfg(test)]
impl<D> Display for FastImageData<D>
where
    D: PixelType + std::fmt::Display,
{
    fn display(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("{}x{} image\n", self.width(), self.height()));
        for row in 0..self.height() as usize {
            s.push_str(&format!("row {row}: "));
            for col in 0..self.width() as usize {
                s.push_str(&format!("{:3} ", self.pixel_slice(row, col)[0]));
            }
            s.push('\n');
        }
        s
    }
}

#[test]
fn test_compare() -> Result<()> {
    let w = 5;
    let h = 6;
    let im10 = FastImageData::<u8>::new(w, h, 10)?;
    let im0 = FastImageData::<u8>::new(w, h, 0)?;
    let im255 = FastImageData::<u8>::new(w, h, 255)?;
    let mut im_dest = FastImageData::<u8>::new(w, h, 99)?;
    let size = im_dest.size();

    {
        println!("im_dest {im_dest:?} {}", im_dest.display());
        ripp::compare_c_8u_c1r(&im10, 10, &mut im_dest, size, CompareOp::Greater)?;
        println!("im_dest {im_dest:?} {}", im_dest.display());
        println!("im0 {im0:?} {}", im0.display());
        assert!(im_dest.all_equal(&im0));
    }

    {
        println!("-----");
        println!("im_dest {im_dest:?} {}", im_dest.display());
        ripp::compare_c_8u_c1r(&im10, 9, &mut im_dest, size, CompareOp::Greater)?;
        println!("im_dest {im_dest:?} {}", im_dest.display());
        println!("im255 {im255:?} {}", im255.display());
        assert!(im_dest.all_equal(&im255));
    }
    Ok(())
}

#[test]
fn test_set_masked() -> Result<()> {
    for w in [1, 2, 3, 31, 32, 33, 127, 128, 129, 511, 512, 513] {
        for h in [1, 2, 3] {
            // mask all zeros
            let mask0 = FastImageData::<u8>::new(w, h, 0)?;
            let mut dest = FastImageData::<u8>::new(w, h, 123)?;
            let sz = dest.size();
            ripp::set_8u_c1mr(2, &mut dest, sz, &mask0)?;
            assert!(dest.all_equal(&FastImageData::<u8>::new(w, h, 123)?));

            // mask all 0xFF
            let mask1 = FastImageData::<u8>::new(w, h, 0xFF)?;
            let mut dest = FastImageData::<u8>::new(w, h, 123)?;
            let sz = dest.size();
            ripp::set_8u_c1mr(2, &mut dest, sz, &mask1)?;
            assert!(dest.all_equal(&FastImageData::<u8>::new(w, h, 2)?));
        }
    }
    Ok(())
}

#[test]
fn test_image_slice() -> Result<()> {
    fn inner<D: PixelType>(value: D) -> Result<()> {
        let w = 5;
        let h = 6;
        let im0: FastImageData<D> = FastImageData::<D>::new(w, h, value)?;
        assert!(im0.image_slice().len() >= (w * h) as usize);
        Ok(())
    }
    inner::<f32>(123.456)?;
    inner::<u8>(123)?;
    Ok(())
}

#[test]
fn test_valid_row_iter() -> Result<()> {
    fn inner<D: PixelType>(value: D) -> Result<()> {
        let w = 5;
        let h = 6;
        let im0: FastImageData<D> = FastImageData::<D>::new(w, h, value)?;
        let mut n_rows = 0;
        for row in im0.valid_row_iter(im0.size())? {
            n_rows += 1;
            assert_eq!(row.len(), w as usize);
        }
        assert_eq!(n_rows, h);
        Ok(())
    }
    inner::<f32>(123.456)?;
    inner::<u8>(123)?;
    Ok(())
}

#[test]
fn test_abs_diff_small() -> Result<()> {
    // This tests strides, padding, etc.
    let w = 5;
    let h = 6;
    let im10 = FastImageData::<u8>::new(w, h, 10)?;
    let im9 = FastImageData::<u8>::new(w, h, 9)?;
    let im1 = FastImageData::<u8>::new(w, h, 1)?;
    let im0 = FastImageData::<u8>::new(w, h, 0)?;

    assert_ne!(im0, im1);
    assert_ne!(im0, im9);
    assert_ne!(im0, im10);
    assert_eq!(im0, im0);
    assert_eq!(im1, im1);
    assert_eq!(im9, im9);
    assert_eq!(im10, im10);

    let mut im_dest = FastImageData::<u8>::new(w, h, 0)?;

    let size = im_dest.size();

    ripp::abs_diff_8u_c1r(&im10, &im9, &mut im_dest, size)?;
    assert_eq!(im_dest, im1);

    ripp::abs_diff_8u_c1r(&im9, &im10, &mut im_dest, size)?;
    assert_eq!(im_dest, im1);

    ripp::abs_diff_8u_c1r(&im9, &im9, &mut im_dest, size)?;
    assert_eq!(im_dest, im0);

    ripp::abs_diff_8u_c1r(&im10, &im10, &mut im_dest, size)?;
    assert_eq!(im_dest, im0);
    Ok(())
}

#[test]
fn test_image_view_zero_height() -> Result<()> {
    let w = 10;
    let h = 10;

    let mut im10 = FastImageData::<u8>::new(w, h, 10)?;
    let sz = fastfreeimage::FastImageSize::new(w, 0);
    let roi = fastfreeimage::FastImageRegion::new(fastfreeimage::Point::new(0, 0), sz);

    {
        let zero_height = fastfreeimage::FastImageView::view_region(&im10, &roi)?;
        assert_eq!(zero_height.size().height(), 0);
    }

    {
        let zero_height = fastfreeimage::MutableFastImageView::view_region(&mut im10, &roi)?;
        assert_eq!(zero_height.size().height(), 0);
    }
    Ok(())
}

#[test]
fn test_abs_diff_size() -> Result<()> {
    // This tests strides, padding, etc.
    for w in [3, 10, 11, 31, 32, 33, 127, 128, 129, 254, 255, 256, 257] {
        for h in [3, 5, 10, 500, 1000] {
            println!("size test 1 w: {w}, h: {h}");
            let im10 = FastImageData::<u8>::new(w, h, 10)?;
            let im9 = FastImageData::<u8>::new(w, h, 9)?;
            let im1 = FastImageData::<u8>::new(w, h, 1)?;
            let im0 = FastImageData::<u8>::new(w, h, 0)?;

            assert_ne!(im0, im1);
            assert_ne!(im0, im9);
            assert_ne!(im0, im10);
            assert_eq!(im0, im0);
            assert_eq!(im1, im1);
            assert_eq!(im9, im9);
            assert_eq!(im10, im10);

            let mut im_dest = FastImageData::<u8>::new(w, h, 0)?;

            let size = im_dest.size();

            ripp::abs_diff_8u_c1r(&im10, &im9, &mut im_dest, size)?;
            assert_eq!(im_dest, im1);

            let roi = fastfreeimage::FastImageSize::new(2, 2);
            ripp::abs_diff_8u_c1r(&im9, &im1, &mut im_dest, roi)?;

            assert_eq!(im_dest.pixel_slice(0, 0)[0], 8);
            assert_eq!(im_dest.pixel_slice(0, 1)[0], 8);
            assert_eq!(im_dest.pixel_slice(1, 0)[0], 8);
            assert_eq!(im_dest.pixel_slice(1, 1)[0], 8);
            assert_eq!(im_dest.pixel_slice(0, 2)[0], 1);
            assert_eq!(im_dest.pixel_slice(1, 2)[0], 1);
            assert_eq!(im_dest.pixel_slice(2, 0)[0], 1);
            assert_eq!(im_dest.pixel_slice(2, 1)[0], 1);
            assert_eq!(im_dest.pixel_slice(2, 2)[0], 1);
        }
    }

    for w in [4, 10, 11, 31, 32, 33, 127, 128, 129, 254, 255, 256, 257] {
        for h in [4, 5, 10, 500, 1000] {
            // Now perform absdiff with two different sized images.
            let im10 = FastImageData::<u8>::new(w, h, 10)?;
            let im9 = FastImageData::<u8>::new(4, 4, 9)?;

            let sz = fastfreeimage::FastImageSize::new(4, 4);

            let mut im_dest = FastImageData::<u8>::new(w, h, 123)?;
            println!("size test 2 w: {w}, h: {h}");
            ripp::abs_diff_8u_c1r(&im9, &im10, &mut im_dest, sz)?;

            // test the result.
            let roi = fastfreeimage::FastImageRegion::new(fastfreeimage::Point::new(0, 0), sz);
            assert_eq!(
                fastfreeimage::FastImageView::view_region(&im_dest, &roi)?,
                FastImageView::view(&FastImageData::<u8>::new(4, 4, 1)?)
            );

            // TODO: test other regions

            // Now swap the order.
            let mut im_dest = FastImageData::<u8>::new(w, h, 123)?;
            ripp::abs_diff_8u_c1r(&im10, &im9, &mut im_dest, sz)?;

            // test the result.
            let roi = fastfreeimage::FastImageRegion::new(fastfreeimage::Point::new(0, 0), sz);
            assert_eq!(
                fastfreeimage::FastImageView::view_region(&im_dest, &roi)?,
                FastImageView::view(&FastImageData::<u8>::new(4, 4, 1)?)
            );

            // TODO: test other regions
        }
    }

    for w in [10, 255, 256, 257] {
        for h in [5, 10, 500, 1000] {
            println!("alignment test w: {w}, h: {h}");
            // Now perform absdiff while messing with alignment. Specifically,
            // we want one of the inputs aligned on SIMD boundaries and the
            // other not. Since FastImageData always allocates on SIMD
            // boundaries, we take a view which is not aligned.
            let im10 = FastImageData::<u8>::new(w, h, 10)?;
            let im9 = FastImageData::<u8>::new(4, 4, 9)?;

            let sz = fastfreeimage::FastImageSize::new(4, 4);

            let mut im_dest = FastImageData::<u8>::new(w, h, 123)?;

            // Here is the unaligned view.
            let roi = fastfreeimage::FastImageRegion::new(fastfreeimage::Point::new(3, 1), sz);
            let im10_view = fastfreeimage::FastImageView::view_region(&im10, &roi)?;
            let mut im_dest_view =
                fastfreeimage::MutableFastImageView::view_region(&mut im_dest, &roi)?;

            ripp::abs_diff_8u_c1r(&im9, &im10_view, &mut im_dest_view, sz)?;

            // test the result.
            // let roi = fastfreeimage::FastImageRegion::new(fastfreeimage::Point::new(0, 0), sz);
            assert_eq!(
                im_dest_view,
                MutableFastImageView::view(&mut FastImageData::<u8>::new(4, 4, 1)?)
            );

            // TODO: test other regions

            // // Now swap the order.
            // let mut im_dest = FastImageData::<u8>::new(w, h, 123)?;
            // ripp::abs_diff_8u_c1r(&im10, &im9, &mut im_dest, &sz)?;

            // // test the result.
            // let roi = fastfreeimage::FastImageRegion::new(fastfreeimage::Point::new(0, 0), sz);
            // assert_eq!(
            //     fastfreeimage::FastImageView::view_region(&im_dest, &roi)?,
            //     FastImageView::view(&FastImageData::<u8>::new(4, 4, 1)?)
            // );
        }
    }

    Ok(())
}

#[test]
fn test_abs_diff_large() -> Result<()> {
    // I was getting suspiciously fast benchmarks on big images and wanted to
    // check there were no numerical errors.
    let w = 1280;
    let h = 1024;

    let im10 = FastImageData::<u8>::new(w, h, 10)?;
    let im9 = FastImageData::<u8>::new(w, h, 9)?;
    let im1 = FastImageData::<u8>::new(w, h, 1)?;
    let im0 = FastImageData::<u8>::new(w, h, 0)?;

    assert_ne!(im0, im1);
    assert_ne!(im0, im9);
    assert_ne!(im0, im10);
    assert_eq!(im0, im0);
    assert_eq!(im1, im1);
    assert_eq!(im9, im9);
    assert_eq!(im10, im10);

    let mut im_dest = FastImageData::<u8>::new(w, h, 0)?;

    let size = im_dest.size();

    ripp::abs_diff_8u_c1r(&im10, &im9, &mut im_dest, size)?;
    assert_eq!(im1, im_dest);

    ripp::abs_diff_8u_c1r(&im9, &im10, &mut im_dest, size)?;
    assert_eq!(im1, im_dest);

    ripp::abs_diff_8u_c1r(&im9, &im9, &mut im_dest, size)?;
    assert_eq!(im0, im_dest);
    Ok(())
}

#[test]
fn test_add_weighted_in_place() -> Result<()> {
    let w = 5;
    let h = 6;
    {
        let mut im_dest = FastImageData::<f32>::new(w, h, 12.0)?;
        let im4 = FastImageData::<u8>::new(w, h, 4)?;

        ripp::add_weighted_8u32f_c1ir(&im4, &mut im_dest, im4.size(), 0.25)?;

        let im10 = FastImageData::<f32>::new(w, h, 10.0)?;
        assert!(im_dest.all_equal(im10));
    }

    {
        let mut im_dest = FastImageData::<f32>::new(w, h, 4.0)?;
        let im0 = FastImageData::<u8>::new(w, h, 0)?;

        ripp::add_weighted_8u32f_c1ir(&im0, &mut im_dest, im0.size(), 0.25)?;

        let im3 = FastImageData::<f32>::new(w, h, 3.0)?;
        assert!(im_dest.all_equal(im3));
    }

    {
        let mut im_dest = FastImageData::<f32>::new(w, h, 0.0)?;
        let im4 = FastImageData::<u8>::new(w, h, 4)?;

        ripp::add_weighted_8u32f_c1ir(&im4, &mut im_dest, im4.size(), 0.25)?;

        let im1 = FastImageData::<f32>::new(w, h, 1.0)?;
        assert!(im_dest.all_equal(im1));
    }

    {
        let mut im_dest = FastImageData::<f32>::new(w, h, 12.0)?;
        let im4 = FastImageData::<f32>::new(w, h, 4.0)?;

        ripp::add_weighted_32f_c1ir(&im4, &mut im_dest, im4.size(), 0.25)?;

        let im10 = FastImageData::<f32>::new(w, h, 10.0)?;
        assert!(im_dest.all_equal(im10));
    }
    Ok(())
}

#[test]
fn test_min_max() -> Result<()> {
    let w = 20;
    let h = 20;

    let mut im = FastImageData::<u8>::new(w, h, 10)?;
    im.pixel_slice_mut(4, 3)[0] = 20;
    im.pixel_slice_mut(14, 13)[0] = 9;

    let (min_value, loc) = ripp::min_indx_8u_c1r(&im, im.size())?;
    assert!(loc.x() == 13);
    assert!(loc.y() == 14);
    assert!(min_value == 9);

    let (max_value, loc) = ripp::max_indx_8u_c1r(&im, im.size())?;
    assert!(loc.x() == 3);
    assert!(loc.y() == 4);
    assert!(max_value == 20);
    Ok(())
}

fn eigen_2x2_real(a: f64, b: f64, c: f64, d: f64) -> Result<(f64, f64, f64, f64), ()> {
    if c == 0.0 {
        return Err(()); // will face divide by zero
    }
    let inside = a * a + 4.0 * b * c - 2.0 * a * d + d * d;
    let inside = f64::sqrt(inside);
    let eval_a = 0.5 * (a + d - inside);
    let eval_b = 0.5 * (a + d + inside);
    let evec_a1 = (-a + d + inside) / (-2.0 * c);
    let evec_b1 = (-a + d - inside) / (-2.0 * c);
    Ok((eval_a, evec_a1, eval_b, evec_b1))
}

#[test]
fn test_threshold_val_8u_c1ir() -> Result<()> {
    for w in [5, 6, 7, 31, 32, 33, 127, 128, 129, 511, 512, 513] {
        for h in [1, 5] {
            let mut im = FastImageData::<u8>::new(w, h, 0)?;
            im.pixel_slice_mut(0, 0)[0] = 20;
            im.pixel_slice_mut(0, 1)[0] = 21;
            im.pixel_slice_mut(0, 2)[0] = 22;
            im.pixel_slice_mut(0, 3)[0] = 23;
            im.pixel_slice_mut(0, 4)[0] = 24;

            // less than
            let mut im2 = im.clone();
            let size = im.size();
            ripp::threshold_val_8u_c1ir(&mut im2, size, 22, 0, CompareOp::Less)?;

            let mut expected = FastImageData::<u8>::new(w, h, 0)?;
            expected.pixel_slice_mut(0, 0)[0] = 0;
            expected.pixel_slice_mut(0, 1)[0] = 0;
            expected.pixel_slice_mut(0, 2)[0] = 22;
            expected.pixel_slice_mut(0, 3)[0] = 23;
            expected.pixel_slice_mut(0, 4)[0] = 24;
            assert!(im2.all_equal(expected));

            let mut im2 = im.clone();
            let size = fastfreeimage::FastImageSize::new(5, 1);
            ripp::threshold_val_8u_c1ir(&mut im2, size, 22, 123, CompareOp::Less)?;

            let mut expected = FastImageData::<u8>::new(w, h, 0)?;
            expected.pixel_slice_mut(0, 0)[0] = 123;
            expected.pixel_slice_mut(0, 1)[0] = 123;
            expected.pixel_slice_mut(0, 2)[0] = 22;
            expected.pixel_slice_mut(0, 3)[0] = 23;
            expected.pixel_slice_mut(0, 4)[0] = 24;
            assert!(im2.all_equal(expected));

            // greater than
            let mut im2 = im.clone();
            let size = im.size();
            ripp::threshold_val_8u_c1ir(&mut im2, size, 22, 0, CompareOp::Greater)?;

            let mut expected = FastImageData::<u8>::new(w, h, 0)?;
            expected.pixel_slice_mut(0, 0)[0] = 20;
            expected.pixel_slice_mut(0, 1)[0] = 21;
            expected.pixel_slice_mut(0, 2)[0] = 22;
            expected.pixel_slice_mut(0, 3)[0] = 0;
            expected.pixel_slice_mut(0, 4)[0] = 0;
            assert!(im2.all_equal(expected));

            let mut im2 = im.clone();
            let size = fastfreeimage::FastImageSize::new(5, 1);
            ripp::threshold_val_8u_c1ir(&mut im2, size, 22, 123, CompareOp::Greater)?;

            let mut expected = FastImageData::<u8>::new(w, h, 0)?;
            expected.pixel_slice_mut(0, 0)[0] = 20;
            expected.pixel_slice_mut(0, 1)[0] = 21;
            expected.pixel_slice_mut(0, 2)[0] = 22;
            expected.pixel_slice_mut(0, 3)[0] = 123;
            expected.pixel_slice_mut(0, 4)[0] = 123;
            assert!(im2.all_equal(expected));
        }
    }

    Ok(())
}

#[test]
fn test_get_orientation() -> Result<()> {
    let w = 20;
    let h = 20;
    let mut im = FastImageData::<u8>::new(w, h, 0)?;

    let expected_slope = 1.618; // TODO actually check that this has a slope of ~1.618
    im.pixel_slice_mut(4, 3)[0] = 1;
    im.pixel_slice_mut(5, 3)[0] = 1;
    im.pixel_slice_mut(5, 4)[0] = 1;
    im.pixel_slice_mut(6, 4)[0] = 1;

    let mut moments = MomentState::new(fastfreeimage::AlgorithmHint::Fast)?;
    ripp::moments_8u_c1r(&im, im.size(), &mut moments)?;
    {
        let mu00 = moments.spatial(0, 0, 0, &fastfreeimage::Point::new(0, 0))?;
        approx::assert_relative_eq!(mu00, 4.0);
        let mu10 = moments.spatial(1, 0, 0, &fastfreeimage::Point::new(0, 0))?;
        approx::assert_relative_eq!(mu10, 14.0);
        let mu01 = moments.spatial(0, 1, 0, &fastfreeimage::Point::new(0, 0))?;
        approx::assert_relative_eq!(mu01, 20.0);
    }

    // {
    //     let mu00 = moments
    //         .spatial(0, 0, 0, &fastfreeimage::Point::new(5, 10))
    //         ?;
    //     approx::assert_relative_eq!(mu00, 4.0);
    //     let mu10 = moments
    //         .spatial(1, 0, 0, &fastfreeimage::Point::new(5, 10))
    //         ?;
    //     approx::assert_relative_eq!(mu10, 34.0);
    //     let mu01 = moments
    //         .spatial(0, 1, 0, &fastfreeimage::Point::new(5, 10))
    //         ?;
    //     approx::assert_relative_eq!(mu01, 60.0);
    // }

    let uu11 = moments.central(1, 1, 0)?;
    approx::assert_relative_eq!(uu11, 1.0);

    let uu20 = moments.central(2, 0, 0)?;
    approx::assert_relative_eq!(uu20, 1.0);
    let uu02 = moments.central(0, 2, 0)?;
    approx::assert_relative_eq!(uu02, 2.0);

    let (eval_a, evec_a1, eval_b, evec_b1) = eigen_2x2_real(uu20, uu11, uu11, uu02)
        .map_err(|()| anyhow::anyhow!("eigendecomposition failed"))?;
    let rise = 1.0;
    let (run, _eccentricity) = if eval_a > eval_b {
        (evec_a1, eval_a / eval_b)
    } else {
        (evec_b1, eval_b / eval_a)
    };
    let slope = rise / run;
    approx::assert_relative_eq!(expected_slope, slope, epsilon = 1e-4);
    Ok(())
}

macro_rules! gen_test_alloc {
    ($ty:ty, $pixel_val:expr_2021, $single_val:expr_2021, $name:ident) => {
        #[test]
        fn $name() {
            let ws = vec![1, 2, 3, 31, 32, 33, 62, 63, 64, 65, 66];
            let h = 10;
            for w in ws.iter() {
                let im = fastfreeimage::FastImageData::<$ty>::new(*w, h, $pixel_val).unwrap();
                println!("width: {}, stride: {}", w, im.stride());

                // Test the value of the last valid element.
                let n_elements_per_row = im.stride() as usize / std::mem::size_of::<$ty>();
                let last_valid_idx = n_elements_per_row * (im.height() as usize - 1);
                let last_valid_element = im.image_slice()[last_valid_idx];
                assert!(last_valid_element == $single_val);

                let full_slice = im.image_slice();
                let bytes_per_element = std::mem::size_of::<$ty>();
                let elements_per_stride = im.stride() as usize / bytes_per_element;
                println!(
                    "bytes_per_element: {}, elements_per_stride: {}",
                    bytes_per_element, elements_per_stride
                );
                assert!(full_slice.len() == elements_per_stride * h as usize);

                // Check for out-of-bounds memory access, this could segfault if alloc were problematic.
                let last_element = full_slice[full_slice.len() - 1];
                println!("last_element: {}", last_element);
            }
        }
    };
}

gen_test_alloc!(u8, 1, 1, test_alloc_u8_c1);
gen_test_alloc!(f32, 1.0, 1.0, test_alloc_f32_c1);
