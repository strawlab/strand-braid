// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use braid_types::{
    FlydraFloatTimestampLocal, FlydraRawUdpPacket, FlydraRawUdpPoint, HostClock,
    TriggerClockInfoRow, Triggerbox,
};

fn make_test_packet() -> FlydraRawUdpPacket {
    let cam_name = "cam_id".to_string();
    let timestamp = 12.34;
    let timestamp = Some(FlydraFloatTimestampLocal::<Triggerbox>::from_f64(timestamp));
    let cam_received_time = FlydraFloatTimestampLocal::<HostClock>::from_f64(123.456);
    let device_timestamp = Some(123456);
    let block_id = Some(987654);
    let framenumber = 42;

    let points: Vec<FlydraRawUdpPoint> = vec![];

    FlydraRawUdpPacket {
        cam_name,
        timestamp,
        cam_received_time,
        device_timestamp,
        block_id,
        framenumber,
        points,
    }
}

fn make_test_point() -> FlydraRawUdpPoint {
    FlydraRawUdpPoint {
        x0_abs: 12.34,
        y0_abs: 56.78,
        area: 11.1,
        maybe_slope_eccentricty: Some((22.2, 33.3)),
        cur_val: 13,
        mean_val: 12345.0,
        sumsqf_val: 55.5,
    }
}

/// The bytes written as hexadecimal digits, with any whitespace between them.
fn unhex(hex: &str) -> Vec<u8> {
    let digits: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

/// Encode as Strand Camera does for Braid: with the "self-described CBOR" tag.
fn self_described<T: serde::Serialize>(value: &T) -> Vec<u8> {
    cbor2::to_vec(&cbor2::tag::RequireExact::<_, 55799>(value)).unwrap()
}

/// `make_test_point()` as `serde_cbor` 0.11 encoded it with `self_describe()`,
/// which is what Strand Camera did up to 1.0.0-rc.6.
const POINT_FROM_1_0_0_RC_6: &str = "
    d9d9f7a76678305f616273fb4028ae147ae147ae6679305f616273fb404c63d7
    0a3d70a46461726561fb4026333333333333776d617962655f736c6f70655f65
    6363656e74726963747982fb4036333333333333fb4040a66666666666676375
    725f76616c0d686d65616e5f76616cfa4640e4006a73756d7371665f76616cf9
    52f0";

/// `make_test_packet()` with `make_test_point()` as its only point, likewise.
const PACKET_FROM_1_0_0_RC_6: &str = "
    d9d9f7a76863616d5f6e616d656663616d5f69646974696d657374616d70fb40
    28ae147ae147ae7163616d5f72656365697665645f74696d65fb405edd2f1a9f
    be77706465766963655f74696d657374616d701a0001e24068626c6f636b5f69
    641a000f12066b6672616d656e756d626572182a66706f696e747381a7667830
    5f616273fb4028ae147ae147ae6679305f616273fb404c63d70a3d70a4646172
    6561fb4026333333333333776d617962655f736c6f70655f656363656e747269
    63747982fb4036333333333333fb4040a66666666666676375725f76616c0d68
    6d65616e5f76616cfa4640e4006a73756d7371665f76616cf952f0";

/// A packet with no trigger timestamp, no device timestamp and no block id,
/// and with two points of which the second has no slope, likewise.
const BARE_PACKET_FROM_1_0_0_RC_6: &str = "
    d9d9f7a76863616d5f6e616d656f4261736c65722d3430343534333935697469
    6d657374616d70f97e007163616d5f72656365697665645f74696d65fb41da8c
    ae8cd00000706465766963655f74696d657374616d70f668626c6f636b5f6964
    f66b6672616d656e756d6265722066706f696e747382a76678305f616273fb40
    28ae147ae147ae6679305f616273fb404c63d70a3d70a46461726561fb402633
    3333333333776d617962655f736c6f70655f656363656e74726963747982fb40
    36333333333333fb4040a66666666666676375725f76616c0d686d65616e5f76
    616cfa4640e4006a73756d7371665f76616cf952f0a76678305f616273f93800
    6679305f616273fb404c63d70a3d70a46461726561fb4026333333333333776d
    617962655f736c6f70655f656363656e747269637479f6676375725f76616c18
    ff686d65616e5f76616cfa4640e4006a73756d7371665f76616cf952f0";

fn make_bare_test_packet() -> FlydraRawUdpPacket {
    FlydraRawUdpPacket {
        cam_name: "Basler-40454395".to_string(),
        timestamp: None,
        cam_received_time: FlydraFloatTimestampLocal::<HostClock>::from_f64(1781709363.25),
        device_timestamp: None,
        block_id: None,
        framenumber: -1,
        points: vec![
            make_test_point(),
            FlydraRawUdpPoint {
                x0_abs: 0.5,
                maybe_slope_eccentricty: None,
                cur_val: 255,
                ..make_test_point()
            },
        ],
    }
}

/// The bytes on the wire are what they were with `serde_cbor`, so Strand
/// Camera and Braid of this version and of 1.0.0-rc.6 understand each other.
#[test]
fn test_cbor_point() -> eyre::Result<()> {
    let pt_orig = make_test_point();
    let from_rc_6 = unhex(POINT_FROM_1_0_0_RC_6);

    assert_eq!(self_described(&pt_orig), from_rc_6);

    // decode it.
    let pt_new: FlydraRawUdpPoint = cbor2::from_slice(&from_rc_6)?;
    assert_eq!(pt_new, pt_orig);
    Ok(())
}

#[test]
fn test_cbor_packet() -> eyre::Result<()> {
    let mut packet_orig = make_test_packet();
    packet_orig.points.push(make_test_point());

    for (packet_orig, from_rc_6) in [
        (packet_orig, unhex(PACKET_FROM_1_0_0_RC_6)),
        (make_bare_test_packet(), unhex(BARE_PACKET_FROM_1_0_0_RC_6)),
    ] {
        assert_eq!(self_described(&packet_orig), from_rc_6);

        // decode it.
        let packet_new: FlydraRawUdpPacket = cbor2::from_slice(&from_rc_6)?;
        assert_eq!(packet_new, packet_orig);

        // The tag is three bytes in front of the item, and not needed to decode it.
        assert_eq!(from_rc_6[..3], [0xd9, 0xd9, 0xf7]);
        assert_eq!(cbor2::to_vec(&packet_orig)?, from_rc_6[3..]);
        let packet_new: FlydraRawUdpPacket = cbor2::from_slice(&from_rc_6[3..])?;
        assert_eq!(packet_new, packet_orig);
    }
    Ok(())
}

#[test]
fn test_serialize_timestamps_to_csv() -> eyre::Result<()> {
    let t1_orig = 123.123456789;
    let t2_orig = FlydraFloatTimestampLocal::<HostClock>::from(
        "2100-01-01T00:01:01Z".parse::<jiff::Timestamp>()?,
    )
    .as_f64();
    let row_orig = TriggerClockInfoRow {
        start_timestamp: strand_datetime_conversion::f64_to_datetime(t1_orig).into(),
        framecount: 123,
        tcnt: 45,
        stop_timestamp: strand_datetime_conversion::f64_to_datetime(t2_orig).into(),
    };

    let mut wtr = csv::Writer::from_writer(vec![]);
    wtr.serialize(&row_orig)?;
    let buf = wtr.into_inner()?;

    let mut rdr = csv::Reader::from_reader(buf.as_slice());
    let mut iter = rdr.deserialize();

    let row_found: TriggerClockInfoRow = iter.next().unwrap()?;
    assert_eq!(row_orig, row_found);

    let t1_found = row_found.start_timestamp.as_f64();
    assert_eq!(t1_orig, t1_found);
    let t2_found = row_found.stop_timestamp.as_f64();
    assert_eq!(t2_orig, t2_found);

    Ok(())
}

/// A camera built before `feature_detect_settings` existed does not send it.
/// Braid must still accept its registration, reading the field as `None`.
#[test]
fn register_new_camera_without_feature_detect_settings() -> eyre::Result<()> {
    use braid_types::{PngImageData, RawCamName, RegisterNewCamera};

    let older_camera = serde_json::json!({
        "raw_cam_name": "Basler-1234",
        "http_camserver_info": null,
        "cam_settings_data": null,
        "current_image_png": {"data": []},
        "camera_periodic_signal_period_usec": null,
    });

    let msg: RegisterNewCamera = serde_json::from_value(older_camera)?;
    assert_eq!(msg.raw_cam_name, RawCamName::new("Basler-1234".to_string()));
    assert!(msg.feature_detect_settings.is_none());

    // And the current form round-trips.
    let current = RegisterNewCamera {
        raw_cam_name: RawCamName::new("Basler-1234".to_string()),
        http_camserver_info: None,
        cam_settings_data: None,
        feature_detect_settings: Some(braid_types::UpdateFeatureDetectSettings {
            current_feature_detect_settings: Default::default(),
        }),
        current_image_png: PngImageData::from(Vec::new()),
        camera_periodic_signal_period_usec: None,
    };
    let buf = serde_json::to_string(&current)?;
    assert_eq!(current, serde_json::from_str(&buf)?);
    Ok(())
}
