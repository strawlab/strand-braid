// Copyright (C) The Retina Authors
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// This file originates from the Retina project by Scott Lamb
// <slamb@slamb.org> (https://github.com/scottlamb/retina).

use serde::{Deserialize, Serialize};

/// The Unix epoch as an [`NtpTimestamp`].
pub(crate) const UNIX_EPOCH: NtpTimestamp = NtpTimestamp((2_208_988_800) << 32);

/// A wallclock time represented using the format of the Network Time Protocol.
///
/// NTP timestamps are in a fixed-point representation of seconds since
/// 0h UTC on 1 January 1900. The top 32 bits represent the integer part
/// (wrapping around every 68 years) and the bottom 32 bits represent the
/// fractional part.
///
/// This is a simple wrapper around a `u64` in that format, with a `Display`
/// impl that writes the timestamp as a human-readable string. Currently this
/// assumes the time is within 68 years of 1970; the string will be incorrect
/// after `2038-01-19T03:14:07Z`.
///
/// An `NtpTimestamp` isn't necessarily gathered from a real NTP server.
/// Reported NTP timestamps are allowed to jump backwards and/or be complete
/// nonsense.
///
/// The NTP timestamp of the Unix epoch is available via the constant [`UNIX_EPOCH`].
#[derive(Copy, Clone, PartialEq, PartialOrd, Eq, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct NtpTimestamp(pub u64);

impl std::fmt::Display for NtpTimestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let date_time = strand_datetime_conversion::to_local(&jiff::Timestamp::from(*self));
        write!(f, "{}", date_time.strftime("%FT%T%.3f%:z"))
    }
}

impl std::fmt::Debug for NtpTimestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Write both the raw and display forms.
        write!(f, "{} /* {} */", self.0, self)
    }
}

fn timestamp_to_ntp(orig: jiff::Timestamp) -> Result<NtpTimestamp, std::num::TryFromIntError> {
    // 1900-01-01T00:00:00Z
    let epoch = jiff::Timestamp::constant(-2_208_988_800, 0);
    let elapsed: jiff::SignedDuration = orig - epoch;
    let sec_since_epoch: u32 = elapsed.as_secs().try_into()?;
    let nanos = elapsed.subsec_nanos();
    let frac = f64::from(nanos) / 1e9;
    let frac_int = (frac * f64::from(u32::MAX)).round() as u32;
    let val = (u64::from(sec_since_epoch) << 32) + u64::from(frac_int);
    Ok(NtpTimestamp(val))
}

impl TryFrom<jiff::Timestamp> for NtpTimestamp {
    type Error = std::num::TryFromIntError;
    fn try_from(orig: jiff::Timestamp) -> Result<Self, Self::Error> {
        timestamp_to_ntp(orig)
    }
}

impl From<NtpTimestamp> for jiff::Timestamp {
    fn from(orig: NtpTimestamp) -> Self {
        let since_epoch = orig.0.wrapping_sub(UNIX_EPOCH.0);
        let sec_since_epoch = (since_epoch >> 32) as u32;
        let frac_int = (since_epoch & 0xFFFF_FFFF) as u32;
        let frac = frac_int as f64 / f64::from(u32::MAX);
        let nanos = (frac * 1e9).round() as i32;
        let timedelta = jiff::SignedDuration::new(i64::from(sec_since_epoch), nanos);
        jiff::Timestamp::UNIX_EPOCH + timedelta
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ORIG_STR: &str = "2024-02-17T21:14:34.013+01:00";

    #[test]
    fn test_ntp_roundtrip() -> eyre::Result<()> {
        let orig: jiff::Timestamp = ORIG_STR.parse()?;
        let ntp_timestamp = timestamp_to_ntp(orig)?;
        let display = format!("{ntp_timestamp}");
        let parsed: jiff::Timestamp = display.parse()?;
        assert_eq!(orig, parsed);
        Ok(())
    }

    #[test]
    fn test_ntp_roundtrip_raw() -> eyre::Result<()> {
        let orig: jiff::Timestamp = ORIG_STR.parse()?;
        let ntp_timestamp = timestamp_to_ntp(orig)?;
        let parsed: jiff::Timestamp = ntp_timestamp.into();
        assert_eq!(orig, parsed);
        Ok(())
    }

    #[test]
    fn test_ntp_decode() -> eyre::Result<()> {
        let orig: jiff::Timestamp = ORIG_STR.parse()?;
        assert_eq!(timestamp_to_ntp(orig)?, NtpTimestamp(16824201542114736079));
        Ok(())
    }

    fn assert_roundtrip_equal(n0: NtpTimestamp) {
        let dt1 = jiff::Timestamp::from(n0);
        let n1 = NtpTimestamp::try_from(dt1).unwrap();
        let dt2: jiff::Timestamp = n1.into();
        assert_eq!(dt1, dt2);
    }

    #[test]
    fn test_now() -> eyre::Result<()> {
        let dt0 = jiff::Timestamp::now();
        let n0 = NtpTimestamp::try_from(dt0)?;
        assert_roundtrip_equal(n0);
        Ok(())
    }

    #[test]
    fn test_float_rounding() {
        // This magic number was found empirically to fail when conversion to a
        // floating-point fractional second did not round correctly. The bug has
        // now been fixed but this test ensures it does not occur again.
        assert_roundtrip_equal(NtpTimestamp(16834755242908219071));
    }
}
