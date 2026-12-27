// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use flydra_feature_detector::{BackgroundUpdateMode, FlydraFeatureDetector, TimingInfo, UfmfState};
use strand_dynamic_frame::DynamicFrame;

fn init() {
    let _ = env_tracing_logger::initiate_logging::<&str>(None, false, None);
}

#[tokio::test]
async fn track_small() -> eyre::Result<()> {
    // At some point, I was having trouble tracking small frames, so I wrote
    // this test.

    const W: u32 = 32;
    const H: u32 = 16;
    let stride = usize::try_from(W).unwrap();

    init();

    let cfg = flydra_feature_detector_types::ImPtDetectCfg::default();

    let mut ft = FlydraFeatureDetector::new(
        &braid_types::RawCamName::new("small-test-image".to_string()),
        W,
        H,
        cfg,
        None,
        None,
        BackgroundUpdateMode::Synchronous,
    )?;

    let buf = vec![0; stride * H as usize];
    let pixel_format = machine_vision_formats::PixFmt::Mono8;
    let frame = DynamicFrame::from_buf(W, H, stride, buf, pixel_format).unwrap();
    let ufmf_state = UfmfState::Stopped;
    let fno = 0;
    let timestamp = jiff::Timestamp::new(1431648000, 0).unwrap();
    let maybe_found =
        ft.process_new_frame(&frame, ufmf_state, TimingInfo::minimal(fno, timestamp))?;
    println!("maybe_found: {:?}", maybe_found);
    assert_eq!(maybe_found.0.points.len(), 0);
    Ok(())
}

#[tokio::test]
async fn track_moving_stride() -> eyre::Result<()> {
    // Test with stride not equal width and moving point.
    const W: u32 = 31;
    const STRIDE: usize = 32;
    const H: u32 = 16;

    init();

    let cfg = flydra_feature_detector_types::ImPtDetectCfg::default();

    let mut ft = FlydraFeatureDetector::new(
        &braid_types::RawCamName::new("moving".to_string()),
        W,
        H,
        cfg,
        None,
        None,
        BackgroundUpdateMode::Synchronous,
    )?;

    for fno in 0..100 {
        let mut buf = vec![0; STRIDE * (H as usize - 1) + W as usize];

        let x_pos = fno % W as usize;
        let y_pos = fno % H as usize;

        let buf_idx = y_pos * STRIDE + x_pos;
        buf[buf_idx] = 255;

        let pixel_format = machine_vision_formats::PixFmt::Mono8;
        let frame = DynamicFrame::from_buf(W, H, STRIDE, buf, pixel_format).unwrap();
        let ufmf_state = UfmfState::Stopped;
        let timing_info = TimingInfo::minimal(fno, jiff::Timestamp::new(1431648000, 0).unwrap());
        let found_points = ft
            .process_new_frame(&frame, ufmf_state, timing_info)?
            .0
            .points
            .into_iter()
            .map(|pt| (pt.x0_abs, pt.y0_abs))
            .collect::<Vec<_>>();
        println!("maybe_found: {found_points:?}, {x_pos},{y_pos}");
    }
    Ok(())
}

/// The `f32` values of the first keyframe of type `name` in the UFMF file
/// `ufmf`, which must be of a `w` by `h` image.
fn keyframe_f32(ufmf: &[u8], name: &[u8], w: u16, h: u16) -> Vec<f32> {
    // A keyframe chunk starts with the chunk type (0), the length of the name
    // and the name.
    let mut start = vec![0, u8::try_from(name.len()).unwrap()];
    start.extend_from_slice(name);
    let pos = ufmf
        .windows(start.len())
        .position(|window| window == start)
        .expect("keyframe is in the file");
    // Then come the data type, the width, the height and the timestamp.
    let header = &ufmf[pos + start.len()..][..13];
    assert_eq!(header[0], b'f');
    assert_eq!(header[1..3], w.to_le_bytes());
    assert_eq!(header[3..5], h.to_le_bytes());
    let n_bytes = usize::from(w) * usize::from(h) * 4;
    let (values, _) = ufmf[pos + start.len() + 13..][..n_bytes].as_chunks::<4>();
    values.iter().map(|v| f32::from_le_bytes(*v)).collect()
}

#[tokio::test]
async fn background_keyframes_hold_every_pixel() -> eyre::Result<()> {
    // The width is not a multiple of the row alignment of the background
    // images, so their rows are padded.
    const W: u16 = 31;
    const H: u16 = 16;
    const STRIDE: usize = 32;
    const VALUE: u8 = 10;
    const N_FRAMES: usize = 50;

    init();

    let mut ft = FlydraFeatureDetector::new(
        &braid_types::RawCamName::new("keyframes".to_string()),
        W.into(),
        H.into(),
        flydra_feature_detector_types::ImPtDetectCfg::default(),
        None,
        None,
        BackgroundUpdateMode::Synchronous,
    )?;

    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("keyframes.ufmf");
    let mut ufmf_state = UfmfState::Stopped;
    for fno in 0..N_FRAMES {
        // The background images are saved when saving starts, which needs the
        // background model that the first frames build.
        if fno == N_FRAMES - 1 {
            ufmf_state = UfmfState::Starting(path.to_str().unwrap().to_string());
        }
        let buf = vec![VALUE; STRIDE * usize::from(H)];
        let pixel_format = machine_vision_formats::PixFmt::Mono8;
        let frame = DynamicFrame::from_buf(W.into(), H.into(), STRIDE, buf, pixel_format).unwrap();
        let timing_info = TimingInfo::minimal(fno, jiff::Timestamp::new(1431648000, 0).unwrap());
        (_, ufmf_state) = ft.process_new_frame(&frame, ufmf_state, timing_info)?;
    }
    // Close the file.
    drop(ufmf_state);

    let ufmf = std::fs::read(&path)?;
    let n_pixels = usize::from(W) * usize::from(H);
    for (name, expected) in [(&b"mean"[..], 10.0), (b"sumsq", 100.0)] {
        let values = keyframe_f32(&ufmf, name, W, H);
        assert_eq!(values.len(), n_pixels);
        for value in values {
            assert!((value - expected).abs() < 1e-3, "{value} is not {expected}");
        }
    }
    Ok(())
}
