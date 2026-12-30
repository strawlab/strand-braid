// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::{Debug, Formatter};

use crate::*;

/// Trait for timestamp sources.
pub trait Source {}

/// Triggerbox timestamp source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Triggerbox; // Actually, this is not neccesarily from triggerbox. TODO: should rename to "CleverComputation" or something.
impl Source for Triggerbox {}

/// Host clock timestamp source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostClock;
impl Source for HostClock {}

/// A type that represents a timestamp but is serialized to an f64.
// TODO: rename from 'Local' because actually the f64 stamp is UTC.
#[derive(Clone, PartialEq, Eq)]
pub struct FlydraFloatTimestampLocal<S> {
    value_f64: NotNan<f64>,
    source: std::marker::PhantomData<S>,
}

impl<S> Debug for FlydraFloatTimestampLocal<S> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::result::Result<(), std::fmt::Error> {
        let dt: jiff::Timestamp = self.into();
        write!(f, "FlydraFloatTimestampLocal {{ {dt:?} }}")
    }
}

impl<S> From<&jiff::Timestamp> for FlydraFloatTimestampLocal<S> {
    fn from(orig: &jiff::Timestamp) -> Self {
        FlydraFloatTimestampLocal::from_dt(orig)
    }
}

impl<S> From<jiff::Timestamp> for FlydraFloatTimestampLocal<S> {
    fn from(val: jiff::Timestamp) -> FlydraFloatTimestampLocal<S> {
        FlydraFloatTimestampLocal::from_dt(&val)
    }
}

impl<S> From<&jiff::ZonedDateTime> for FlydraFloatTimestampLocal<S> {
    fn from(orig: &jiff::ZonedDateTime) -> Self {
        FlydraFloatTimestampLocal::from_dt(orig)
    }
}

impl<S> From<jiff::ZonedDateTime> for FlydraFloatTimestampLocal<S> {
    fn from(val: jiff::ZonedDateTime) -> FlydraFloatTimestampLocal<S> {
        FlydraFloatTimestampLocal::from_dt(&val)
    }
}

impl<'a, S> From<&'a FlydraFloatTimestampLocal<S>> for jiff::Timestamp {
    fn from(orig: &'a FlydraFloatTimestampLocal<S>) -> jiff::Timestamp {
        strand_datetime_conversion::f64_to_datetime(orig.value_f64.into_inner())
    }
}

impl<S> From<FlydraFloatTimestampLocal<S>> for jiff::Timestamp {
    fn from(orig: FlydraFloatTimestampLocal<S>) -> jiff::Timestamp {
        From::from(&orig)
    }
}

static_assertions::assert_impl_all!(FlydraFloatTimestampLocal<Triggerbox>: PartialEq);

impl<S> FlydraFloatTimestampLocal<S> {
    /// Create a timestamp from a [jiff::Timestamp] or [jiff::ZonedDateTime].
    pub fn from_dt<T>(dt: &T) -> Self
    where
        T: strand_datetime_conversion::AsTimestamp + ?Sized,
    {
        let value_f64 = strand_datetime_conversion::datetime_to_f64(dt);
        let value_f64 = value_f64.try_into().unwrap();
        let source = std::marker::PhantomData;
        Self { value_f64, source }
    }

    /// Create a timestamp from an f64 value.
    pub fn from_f64(value_f64: f64) -> Self {
        assert!(
            !value_f64.is_nan(),
            "cannot convert NaN to FlydraFloatTimestampLocal"
        );
        Self::from_notnan_f64(value_f64.try_into().unwrap())
    }

    /// Create a timestamp from a NotNan f64 value.
    pub fn from_notnan_f64(value_f64: NotNan<f64>) -> Self {
        let source = std::marker::PhantomData;
        Self { value_f64, source }
    }

    #[inline(always)]
    /// Get the timestamp as an f64 value.
    pub fn as_f64(&self) -> f64 {
        self.value_f64.into()
    }
}

/// Compute the trigger time for a particular frame.
///
/// Requires both a clock model (general for all cameras) and a frame offset
/// (which maps the particular frame numbers for a given camera into a
/// synchronized frame number).
#[inline]
pub fn triggerbox_time(
    clock_model: Option<&ClockModel>,
    frame_offset: Option<u64>,
    frame: usize,
) -> Option<FlydraFloatTimestampLocal<Triggerbox>> {
    let frame: u64 = frame.try_into().unwrap();
    if let Some(frame_offset) = frame_offset
        && let Some(cm) = clock_model
    {
        let ts: f64 = ((frame - frame_offset) as f64) * cm.gain + cm.offset;
        let ts = FlydraFloatTimestampLocal::<Triggerbox>::from_f64(ts);
        return Some(ts);
    }
    None
}

#[test]
#[should_panic]
fn test_nan_handling() {
    let _ts = FlydraFloatTimestampLocal::<Triggerbox>::from_f64(f64::NAN);
}

/// Ensure that conversion with particular floating point representation remains
/// fixed. This is important for backwards compatibility of saved data.
#[test]
fn ensure_conversion() -> eyre::Result<()> {
    let t1 = jiff::Timestamp::new(60, 123_456_789)?;
    let t2 = FlydraFloatTimestampLocal::<HostClock>::from(t1);
    let t3 = t2.value_f64.into_inner();
    assert!((t3 - 60.123456789).abs() < 1e-10);
    let t4: jiff::Timestamp = (&t2).into();
    assert_eq!(t1, t4);
    Ok(())
}
