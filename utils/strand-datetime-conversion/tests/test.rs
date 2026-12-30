// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use strand_datetime_conversion::{datetime_to_f64, f64_to_datetime};

fn check_roundtrip(now: &jiff::ZonedDateTime) {
    println!("now {:?}", now);
    let now_f64 = datetime_to_f64(now);
    println!("now_f64 {:?}", now_f64);
    let dt = f64_to_datetime(now_f64);
    println!("dt {:?}", dt);
    let dt_f64 = datetime_to_f64(&dt);

    let diff = now_f64 - dt_f64;

    let epsilon = 1e-6;
    assert!(diff.abs() < epsilon);
}

#[test]
fn test_roundtrip_local() {
    check_roundtrip(&jiff::ZonedDateTime::now());
}

#[test]
fn test_roundtrip_nonlocal() -> Result<(), jiff::Error> {
    let now = strand_datetime_conversion::parse_rfc3339("2016-11-08T00:00:00+05:00")?;
    check_roundtrip(&now);
    Ok(())
}
