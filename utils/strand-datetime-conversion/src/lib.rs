// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Date and time helpers built on [jiff], as used in [Strand
//! Camera](https://strawlab.org/strand-cam) and
//! [Braid](https://strawlab.org/braid).
//!
//! - Convert between [jiff::Timestamp] and the f64 representation
//!   ([datetime_to_f64], [f64_to_datetime]).
//! - Keep datetimes with a fixed UTC offset in a [jiff::ZonedDateTime] and
//!   read and write them as plain RFC 3339 strings ([parse_rfc3339],
//!   [to_rfc3339] and the [rfc3339] serde module). The files we have written
//!   over the years store e.g. `2020-11-04T17:41:58.039288607+01:00`, which
//!   has no time zone annotation in square brackets and is therefore not what
//!   the serde implementation of [jiff::ZonedDateTime] reads or writes.
//! - Name the time zone of a datetime ([iana_time_zone_name]) so it can be
//!   stored next to such a string, and check a stored name against a stored
//!   UTC offset ([time_zone_matches_offset]).
//! - Format filenames with templates written for `chrono` ([format_compat])
//!   and display datetimes as `chrono` did ([display_compat]).

use jiff::{
    Timestamp, ZonedDateTime,
    tz::{Offset, TimeZone},
};

/// A point in time which can be converted to a [Timestamp].
pub trait AsTimestamp {
    /// Return the instant, without any time zone information.
    fn as_timestamp(&self) -> Timestamp;
}

impl AsTimestamp for Timestamp {
    fn as_timestamp(&self) -> Timestamp {
        *self
    }
}

impl AsTimestamp for ZonedDateTime {
    fn as_timestamp(&self) -> Timestamp {
        self.timestamp()
    }
}

impl<T: AsTimestamp + ?Sized> AsTimestamp for &T {
    fn as_timestamp(&self) -> Timestamp {
        (**self).as_timestamp()
    }
}

/// Converts a [Timestamp] or [ZonedDateTime] to an f64 timestamp
/// representation.
///
/// The integer part of the result is seconds since the Unix epoch
/// (1970-01-01 00:00:00 UTC) and the fractional part is the subsecond time.
///
/// # Example
///
/// ```rust
/// use strand_datetime_conversion::datetime_to_f64;
///
/// let dt: jiff::Timestamp = "2023-12-25T15:30:45.123456789Z".parse().unwrap();
/// let timestamp = datetime_to_f64(&dt);
/// assert!( (timestamp - 1703518245.123456789).abs() < 1e-9 );
/// ```
pub fn datetime_to_f64<T>(dt: &T) -> f64
where
    T: AsTimestamp + ?Sized,
{
    let ts = dt.as_timestamp();
    // Floor (not truncate) the seconds so that the subsecond part is always
    // non-negative, also before 1970.
    let nanos = ts.as_nanosecond();
    let secs = nanos.div_euclid(1_000_000_000);
    let nsecs = nanos.rem_euclid(1_000_000_000);
    (secs as f64) + (nsecs as f64 * 1e-9)
}

/// Converts an f64 timestamp to a [Timestamp].
///
/// The integer part of `timestamp_f64` is seconds since the Unix epoch and the
/// fractional part is the subsecond time.
///
/// # Panics
///
/// Panics if the timestamp is not finite or out of range for [Timestamp].
///
/// # Example
///
/// ```rust
/// use strand_datetime_conversion::f64_to_datetime;
///
/// let timestamp = 1703518245.25;
/// let dt = f64_to_datetime(timestamp);
/// assert_eq!(dt.to_string(), "2023-12-25T15:30:45.25Z");
/// ```
pub fn f64_to_datetime(timestamp_f64: f64) -> Timestamp {
    assert!(timestamp_f64.is_finite(), "timestamp is not finite");
    let secs_f = timestamp_f64.floor();
    let secs = secs_f as i64;
    let nsecs = (((timestamp_f64 - secs_f) * 1e9) as i32).min(999_999_999);
    Timestamp::new(secs, nsecs).unwrap()
}

/// Replace the time zone of `dt` with the fixed UTC offset in effect at `dt`.
///
/// The instant and the civil (wall clock) time are unchanged.
pub fn fixed_offset(dt: &ZonedDateTime) -> ZonedDateTime {
    dt.with_time_zone(TimeZone::fixed(dt.offset()))
}

/// The IANA name of the time zone of `dt`, e.g. `Europe/Berlin`.
///
/// This is for a `dt` in the system time zone, as [ZonedDateTime::now] and
/// [to_local] return. It is `None` when the system time zone has no IANA name
/// (it could not be found or is given as a POSIX rule in the `TZ` environment
/// variable) and for a fixed UTC offset other than zero.
///
/// Do not use this on a parsed datetime: an offset of zero is the time zone
/// `UTC` here, which says more than a parsed `+00:00` does.
///
/// Our files store this name next to the datetime, which is itself stored
/// with only its UTC offset. See [time_zone_matches_offset] to check a pair
/// read from a file.
pub fn iana_time_zone_name(dt: &ZonedDateTime) -> Option<String> {
    dt.time_zone().iana_name().map(str::to_string)
}

/// Whether the time zone `name` has, at the instant `dt`, the UTC offset of
/// `dt`.
///
/// This is `false` if `name` is not in the time zone database of this
/// computer. Old names are dropped from the database over the years, so
/// `false` does not show that `name` was wrong when it was written.
///
/// Where a time zone name and a datetime come from different sources (e.g.
/// the name from `textlog.csv` and the datetime from `braid_metadata.yml` in
/// a `.braidz` file), the name is only to be believed if this is `true`.
pub fn time_zone_matches_offset(name: &str, dt: &ZonedDateTime) -> bool {
    TimeZone::get(name).is_ok_and(|tz| tz.to_offset(dt.timestamp()) == dt.offset())
}

/// Express the instant `ts` with the UTC offset `offset`.
pub fn with_offset<T>(ts: &T, offset: Offset) -> ZonedDateTime
where
    T: AsTimestamp + ?Sized,
{
    ts.as_timestamp().to_zoned_datetime(TimeZone::fixed(offset))
}

/// Express the instant `ts` in the system time zone.
pub fn to_local<T>(ts: &T) -> ZonedDateTime
where
    T: AsTimestamp + ?Sized,
{
    ts.as_timestamp().to_zoned_datetime(TimeZone::system())
}

/// Convert the instant `ts` to a [std::time::SystemTime].
///
/// # Panics
///
/// Panics if the instant cannot be represented as a [std::time::SystemTime]
/// on this platform.
pub fn to_system_time<T>(ts: &T) -> std::time::SystemTime
where
    T: AsTimestamp + ?Sized,
{
    ts.as_timestamp()
        .try_into()
        .expect("timestamp not representable as SystemTime")
}

/// Parse an RFC 3339 string such as `2020-11-04T17:41:58.039288607+01:00`
/// into a [ZonedDateTime] with a fixed UTC offset.
///
/// A trailing `Z` gives an offset of zero.
///
/// As `chrono` did when parsing, this also accepts a space before the offset
/// and an offset without a colon, e.g. `2022-11-03 15:56:04.797 +0100`. Such
/// strings are found in the wild.
pub fn parse_rfc3339(s: &str) -> Result<ZonedDateTime, jiff::Error> {
    match parse_rfc3339_strict(s) {
        Ok(dt) => Ok(dt),
        Err(err) => [
            "%Y-%m-%d %H:%M:%S%.f %z",
            "%Y-%m-%d %H:%M:%S%.f %:z",
            "%Y-%m-%dT%H:%M:%S%.f %z",
            "%Y-%m-%dT%H:%M:%S%.f %:z",
        ]
        .into_iter()
        .find_map(|fmt| ZonedDateTime::strptime(fmt, s.trim()).ok())
        .map(|dt| fixed_offset(&dt))
        .ok_or(err),
    }
}

fn parse_rfc3339_strict(s: &str) -> Result<ZonedDateTime, jiff::Error> {
    let ts: Timestamp = s.parse()?;
    let pieces = jiff::fmt::temporal::Pieces::parse(s)?;
    let offset = pieces.to_numeric_offset().unwrap_or(Offset::UTC);
    Ok(ts.to_zoned_datetime(TimeZone::fixed(offset)))
}

/// Format as RFC 3339 with a numeric UTC offset, e.g.
/// `2020-11-04T17:41:58.039288607+01:00`.
///
/// This is like the [std::fmt::Display] implementation of [ZonedDateTime]
/// but does not append the time zone annotation in square brackets.
pub fn to_rfc3339(dt: &ZonedDateTime) -> String {
    dt.timestamp().display_with_offset(dt.offset()).to_string()
}

/// Format for display as e.g. `2020-11-04 17:41:58.039288607 +01:00`.
///
/// This is how `chrono` displayed a datetime, and so how datetimes have long
/// appeared in our program output: the date, the time with 0, 3, 6 or 9
/// subsecond digits (as needed), and the UTC offset.
pub fn display_compat(dt: &ZonedDateTime) -> String {
    let fmt = match dt.subsec_nanosecond() {
        0 => "%Y-%m-%d %H:%M:%S %:z",
        ns if ns % 1_000_000 == 0 => "%Y-%m-%d %H:%M:%S.%3f %:z",
        ns if ns % 1_000 == 0 => "%Y-%m-%d %H:%M:%S.%6f %:z",
        _ => "%Y-%m-%d %H:%M:%S.%9f %:z",
    };
    dt.strftime(fmt).to_string()
}

/// Format `dt` with a `strftime`-like `template`, keeping the meaning `%f` has
/// in `chrono`.
///
/// Our filename templates (e.g. `movie%Y%m%d_%H%M%S.%f_{CAMNAME}.mp4`) are
/// user-visible configuration which predates our use of [jiff]. With `chrono`,
/// `%f` is nanoseconds zero-padded to nine digits whereas [jiff] drops
/// trailing zeros. Here `%f` is formatted as nine digits.
pub fn format_compat(dt: &ZonedDateTime, template: &str) -> Result<String, jiff::Error> {
    jiff::fmt::strtime::format(compat_template(template).as_ref(), dt)
}

fn compat_template(template: &str) -> std::borrow::Cow<'_, str> {
    if !template.contains("%f") {
        return template.into();
    }
    let mut result = String::with_capacity(template.len() + 1);
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        result.push(c);
        if c == '%' {
            match chars.next() {
                Some('f') => result.push_str("9f"),
                Some(next) => result.push(next),
                None => {}
            }
        }
    }
    result.into()
}

/// Serde support for a [ZonedDateTime] stored as a plain RFC 3339 string.
///
/// Use with `#[serde(with = "strand_datetime_conversion::rfc3339")]`. The
/// deserialized value has a fixed UTC offset as its time zone.
pub mod rfc3339 {
    use jiff::ZonedDateTime;
    use serde::{Deserialize, Deserializer, Serializer};

    /// Serialize as e.g. `2020-11-04T17:41:58.039288607+01:00`.
    pub fn serialize<S: Serializer>(dt: &ZonedDateTime, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&dt.timestamp().display_with_offset(dt.offset()))
    }

    /// Deserialize from e.g. `2020-11-04T17:41:58.039288607+01:00`.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<ZonedDateTime, D::Error> {
        let s = std::borrow::Cow::<'de, str>::deserialize(deserializer)?;
        crate::parse_rfc3339(&s).map_err(serde::de::Error::custom)
    }

    /// As the parent module, for `Option<ZonedDateTime>`.
    ///
    /// Use with `#[serde(default, with =
    /// "strand_datetime_conversion::rfc3339::option")]`.
    pub mod option {
        use jiff::ZonedDateTime;
        use serde::{Deserialize, Deserializer, Serializer};

        /// Serialize `None` as none, else as in the parent module.
        pub fn serialize<S: Serializer>(
            dt: &Option<ZonedDateTime>,
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            match dt {
                Some(dt) => {
                    serializer.collect_str(&dt.timestamp().display_with_offset(dt.offset()))
                }
                None => serializer.serialize_none(),
            }
        }

        /// Deserialize none as `None`, else as in the parent module.
        pub fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Option<ZonedDateTime>, D::Error> {
            match Option::<std::borrow::Cow<'de, str>>::deserialize(deserializer)? {
                Some(s) => crate::parse_rfc3339(&s)
                    .map(Some)
                    .map_err(serde::de::Error::custom),
                None => Ok(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_roundtrip() {
        for orig in &[0.0, 123.456, 456.789, 1634378218.4130154, -1.25] {
            let rt = datetime_to_f64(&f64_to_datetime(*orig));
            assert!((orig - rt).abs() < 1e-9, "{orig} != {rt}");
        }
    }

    #[test]
    fn test_precision() -> Result<(), jiff::Error> {
        let t1_orig = 123.123456789;
        let t2: Timestamp = "2100-01-01T00:01:01Z".parse()?;
        let t2_orig = datetime_to_f64(&t2);
        assert_eq!(t2_orig, 4102444861.0);

        // Ensure microsecond precision is kept in floating point representations.
        let t1_bad = t1_orig + 1e-6;
        assert!(t1_orig != t1_bad);

        let t2_bad = t2_orig + 1e-6;
        assert!(t2_orig != t2_bad);
        Ok(())
    }

    #[test]
    fn test_rfc3339() -> Result<(), jiff::Error> {
        let s = "2020-11-04T17:41:58.039288607+01:00";
        let dt = parse_rfc3339(s)?;
        assert_eq!(dt.offset().seconds(), 3600);
        assert_eq!(to_rfc3339(&dt), s);
        assert_eq!(dt.hour(), 17);

        let dt = parse_rfc3339("2020-11-04T16:41:58Z")?;
        assert_eq!(dt.offset().seconds(), 0);
        assert_eq!(to_rfc3339(&dt), "2020-11-04T16:41:58+00:00");

        // Strings with a time zone annotation, as [ZonedDateTime] displays
        // them, are also read.
        let dt = parse_rfc3339("2020-11-04T17:41:58+01:00[Europe/Berlin]")?;
        assert_eq!(to_rfc3339(&dt), "2020-11-04T17:41:58+01:00");

        assert!(parse_rfc3339("2020-11-04T17:41:58").is_err());

        // Relaxed forms which chrono accepted.
        for s in [
            "2022-11-03 15:56:04.797 +0100",
            "2022-11-03 15:56:04.797 +01:00",
            "2022-11-03T15:56:04.797 +0100",
            "2022-11-03 15:56:04.797+01:00",
            "2022-11-03T15:56:04.797+0100",
        ] {
            let dt = parse_rfc3339(s)?;
            assert_eq!(to_rfc3339(&dt), "2022-11-03T15:56:04.797+01:00", "{s}");
        }
        let dt = parse_rfc3339("2022-11-03 15:56:04 -0530")?;
        assert_eq!(to_rfc3339(&dt), "2022-11-03T15:56:04-05:30");
        Ok(())
    }

    #[test]
    fn test_iana_time_zone_name() -> Result<(), jiff::Error> {
        let berlin = TimeZone::get("Europe/Berlin")?;
        let ts: Timestamp = "2026-06-25T15:16:03Z".parse()?;
        let dt = ts.to_zoned_datetime(berlin);
        assert_eq!(iana_time_zone_name(&dt).as_deref(), Some("Europe/Berlin"));
        // The name is not part of what is written.
        assert_eq!(to_rfc3339(&dt), "2026-06-25T17:16:03+02:00");

        assert_eq!(iana_time_zone_name(&fixed_offset(&dt)), None);
        assert_eq!(
            iana_time_zone_name(&ts.to_zoned_datetime(TimeZone::unknown())),
            None
        );
        Ok(())
    }

    #[test]
    fn test_time_zone_matches_offset() -> Result<(), jiff::Error> {
        let summer = parse_rfc3339("2026-06-25T17:16:03+02:00")?;
        let winter = parse_rfc3339("2020-11-04T17:41:58.039288607+01:00")?;
        for dt in [&summer, &winter] {
            assert!(time_zone_matches_offset("Europe/Berlin", dt));
            assert!(!time_zone_matches_offset("UTC", dt));
            assert!(!time_zone_matches_offset("America/New_York", dt));
            assert!(!time_zone_matches_offset("Mars/Olympus", dt));
            assert!(!time_zone_matches_offset("", dt));
        }
        // The same offset, but only for part of the year.
        assert!(time_zone_matches_offset("Africa/Johannesburg", &summer));
        assert!(!time_zone_matches_offset("Africa/Johannesburg", &winter));

        let utc = parse_rfc3339("2026-06-25T15:16:03+00:00")?;
        assert!(time_zone_matches_offset("UTC", &utc));
        assert!(!time_zone_matches_offset("Europe/Berlin", &utc));
        Ok(())
    }

    #[test]
    fn test_serde() -> std::result::Result<(), Box<dyn std::error::Error>> {
        #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
        struct S {
            #[serde(with = "crate::rfc3339")]
            a: ZonedDateTime,
            #[serde(default, with = "crate::rfc3339::option")]
            b: Option<ZonedDateTime>,
            #[serde(default, with = "crate::rfc3339::option")]
            c: Option<ZonedDateTime>,
        }
        // As written by chrono.
        let buf = r#"{"a":"2023-11-14T23:13:20.026490+01:00","b":"2023-11-14T23:13:20-05:30"}"#;
        let s: S = serde_json::from_str(buf)?;
        assert_eq!(s.a.offset().seconds(), 3600);
        assert_eq!(
            s.b.as_ref().unwrap().offset().seconds(),
            -(5 * 3600 + 30 * 60)
        );
        assert_eq!(s.c, None);
        let buf2 = serde_json::to_string(&s)?;
        assert_eq!(
            buf2,
            r#"{"a":"2023-11-14T23:13:20.02649+01:00","b":"2023-11-14T23:13:20-05:30","c":null}"#
        );
        let s2: S = serde_json::from_str(&buf2)?;
        assert_eq!(s, s2);
        Ok(())
    }

    #[test]
    fn test_display_compat() -> Result<(), jiff::Error> {
        for (input, expected) in [
            ("2023-11-14T23:13:20+01:00", "2023-11-14 23:13:20 +01:00"),
            (
                "2023-11-14T23:13:20.5-05:30",
                "2023-11-14 23:13:20.500 -05:30",
            ),
            (
                "2023-11-14T23:13:20.02649Z",
                "2023-11-14 23:13:20.026490 +00:00",
            ),
            (
                "2020-11-04T17:41:58.039288607+01:00",
                "2020-11-04 17:41:58.039288607 +01:00",
            ),
        ] {
            assert_eq!(display_compat(&parse_rfc3339(input)?), expected);
        }
        Ok(())
    }

    #[test]
    fn test_format_compat() -> Result<(), jiff::Error> {
        let dt = parse_rfc3339("2023-11-14T23:13:20.02649+01:00")?;
        assert_eq!(
            format_compat(&dt, "movie%Y%m%d_%H%M%S.%f_{CAMNAME}.mp4")?,
            "movie20231114_231320.026490000_{CAMNAME}.mp4"
        );
        assert_eq!(format_compat(&dt, "100%%f %3f")?, "100%f 026");
        assert_eq!(format_compat(&dt, "%Y%m%d")?, "20231114");
        Ok(())
    }
}
