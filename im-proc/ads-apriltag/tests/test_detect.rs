// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: BSD-2-Clause

use ads_apriltag as apriltag;
use machine_vision_formats::{image_ref::ImageRef, owned::OImage, pixel_format::Mono8};

#[test]
fn test_detect_standard_41h12() {
    let mut td = apriltag::Detector::new().unwrap();
    let tf = apriltag::Family::new_tag_standard_41h12().unwrap();
    td.add_family(tf);

    let file_buf = include_bytes!("frame1.jpg");
    let image = image::load_from_memory(file_buf).unwrap();
    let rgb = convert_image::image_to_rgb8(image).unwrap();

    let dest = convert_image::convert_ref::<_, Mono8>(&rgb).unwrap();
    let detections = td.detect(&dest).unwrap();

    println!("got {} detection(s):", detections.len());
    assert!(detections.len() == 1);
    for det in detections.as_slice().iter() {
        {
            println!(
                "  {{id: {}, center: {:?}, family: {:?}}}",
                det.id(),
                det.center(),
                det.family_type().unwrap()
            );
            assert!(det.id() == 123);
            assert_eq!(det.center()[0], det.h()[2]);
            assert_eq!(det.center()[1], det.h()[5]);
            assert!((det.center()[0] - 272.6).abs() < 0.5);
            assert!((det.center()[1] - 110.9).abs() < 0.5);
        }
    }
}

#[test]
fn test_detect_standard_36h11() {
    let mut td = apriltag::Detector::new().unwrap();
    let tf = apriltag::Family::new_tag_36h11().unwrap();
    td.add_family(tf);

    let file_buf = include_bytes!("frame1.jpg");
    let image = image::load_from_memory(file_buf).unwrap();
    let rgb = convert_image::image_to_rgb8(image).unwrap();

    let dest = convert_image::convert_ref::<_, Mono8>(&rgb).unwrap();
    let detections = td.detect(&dest).unwrap();
    assert!(detections.is_empty());
}

#[test]
fn detect_without_final_row_padding() {
    let mut td = apriltag::Detector::new().unwrap();
    td.add_family(apriltag::Family::new_tag_36h11().unwrap());
    let pixels = [128; 31 * 40 + 32];
    let im = ImageRef::<Mono8>::new(32, 32, 40, &pixels).unwrap();
    assert!(td.detect(&im).unwrap().is_empty());
    assert_eq!(pixels, [128; 31 * 40 + 32]);
    let owned = OImage::<Mono8>::new(32, 32, 40, pixels.to_vec()).unwrap();
    let detections = td.detect(&owned).unwrap();
    drop(owned);
    assert!(detections.is_empty());
}

#[test]
fn rejects_small_image() {
    let mut td = apriltag::Detector::new().unwrap();
    let im = OImage::<Mono8>::new(6, 7, 6, vec![0; 42]).unwrap();
    assert!(matches!(
        td.detect(&im),
        Err(apriltag::Error::InvalidImageLayout {
            width: 6,
            height: 7,
            stride: 6,
            len: 42
        })
    ));
}
