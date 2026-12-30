// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Inspect and query `.braidz` tracking data files.
//!
//! The `braidz-cli` binary is a thin wrapper around [run]. The logic lives in
//! this library so that it can be tested with a fixed timezone and with the
//! output captured.

use anyhow::Context;
use clap::Parser;
use std::{io::Write, path::PathBuf};

mod frame_by_frame;

/// Command line options of the `braidz-cli` binary.
#[derive(Debug, Parser)]
#[command(author, version)]
pub struct Opt {
    /// Input braidz filename
    pub input: PathBuf,

    /// print all data in the `data2d_distorted` table
    #[arg(short, long)]
    pub data2d_distorted: bool,

    /// print frame-by-frame view of all data
    #[arg(short, long)]
    pub frame_by_frame: bool,

    /// timezone for times of day: `file` (the timezone of the recording
    /// computer as stored in the file, or else its UTC offset when the
    /// recording started), `local` (this computer's timezone), `utc`, a
    /// timezone name such as `Europe/Berlin`, or a fixed UTC offset such as
    /// `+02:00`
    #[arg(long, default_value = "file", allow_hyphen_values = true)]
    pub timezone: DisplayTimezone,
}

/// The timezone in which times of day are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisplayTimezone {
    /// The timezone of the recording computer, as stored in the file. For a
    /// file which does not name it, the UTC offset of the recording computer
    /// when the recording started.
    File,
    /// The timezone of the computer running `braidz-cli`.
    Local,
    Utc,
    /// A timezone in the IANA time zone database, e.g. `Europe/Berlin`.
    Named(jiff::tz::TimeZone),
    Fixed(jiff::tz::Offset),
}

impl std::str::FromStr for DisplayTimezone {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "file" => Ok(Self::File),
            "local" => Ok(Self::Local),
            "utc" => Ok(Self::Utc),
            _ => parse_utc_offset(s)
                .map(Self::Fixed)
                .or_else(|| jiff::tz::TimeZone::get(s).ok().map(Self::Named))
                .ok_or_else(|| {
                    format!(
                        "expected `file`, `local`, `utc`, a timezone name such as \
                        `Europe/Berlin` or a UTC offset such as `+02:00`, not `{s}`"
                    )
                }),
        }
    }
}

/// Parse a UTC offset such as `+02:00`, `-0530` or `+01`.
fn parse_utc_offset(s: &str) -> Option<jiff::tz::Offset> {
    ["%:z", "%z"].into_iter().find_map(|fmt| {
        jiff::fmt::strtime::BrokenDownTime::parse(fmt, s)
            .ok()?
            .offset()
    })
}

/// Format a UTC offset as e.g. `+02:00`.
fn display_utc_offset(offset: jiff::tz::Offset) -> String {
    let secs = offset.seconds().unsigned_abs();
    let sign = if offset.is_negative() { '-' } else { '+' };
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    if s == 0 {
        format!("{sign}{h:02}:{m:02}")
    } else {
        format!("{sign}{h:02}:{m:02}:{s:02}")
    }
}

/// The timezone of the recording computer, if the file names one which can
/// be used here.
///
/// `name` is what the file stores as the name of that timezone and
/// `recording_time` when the recording started, with the UTC offset of the
/// recording computer. The timezone is used only if this computer knows it
/// and it has that UTC offset at that time. Otherwise the offset is all we
/// can rely on.
fn recording_timezone(
    name: Option<&str>,
    recording_time: Option<&jiff::ZonedDateTime>,
) -> Option<jiff::tz::TimeZone> {
    let recording_time = recording_time?;
    let tz = jiff::tz::TimeZone::get(name?).ok()?;
    (tz.to_offset(recording_time.timestamp()) == recording_time.offset()).then_some(tz)
}

const LOCAL_DESCRIPTION: &str = "in this computer's timezone";

/// How the header of the frame-by-frame table describes a named timezone.
fn named_timezone_description(tz: &jiff::tz::TimeZone) -> String {
    match tz.iana_name() {
        Some(name) => format!("in the timezone {name}"),
        None => "in an unnamed timezone".to_string(),
    }
}

/// How the header of the frame-by-frame table describes a fixed UTC offset.
fn utc_offset_description(offset: jiff::tz::Offset) -> String {
    format!("at UTC offset {}", display_utc_offset(offset))
}

/// Print the summary of `opt.input`, and any tables requested in `opt`, to
/// `out`.
pub fn run<W: Write>(opt: &Opt, out: &mut W) -> anyhow::Result<()> {
    let attr = std::fs::metadata(&opt.input)
        .with_context(|| format!("Getting file metadata for {}", opt.input.display()))?;

    let mut archive = braidz_parser::braidz_parse_path(&opt.input)
        .with_context(|| format!("Parsing file {}", opt.input.display()))?;

    let summary =
        braidz_parser::summarize_braidz(&archive, opt.input.display().to_string(), attr.len());

    let yaml_buf = strand_yaml::to_string(&summary)?;
    writeln!(out, "{yaml_buf}")?;

    if opt.data2d_distorted {
        writeln!(out, "data2d_distorted table: --------------")?;
        for row in archive.iter_data2d_distorted()? {
            let row = row.context("Reading data2d_distorted table")?;
            writeln!(out, "{row:?}")?;
        }
    }

    if opt.frame_by_frame {
        let recording_time = archive.metadata.original_recording_time.as_ref();
        let (tz, description) = match &opt.timezone {
            DisplayTimezone::File => {
                let named = recording_timezone(
                    archive.metadata.original_recording_time_zone.as_deref(),
                    recording_time,
                );
                match (named, recording_time) {
                    (Some(tz), _) => {
                        let description = named_timezone_description(&tz);
                        (tz, description)
                    }
                    (None, Some(recording_time)) => {
                        let offset = recording_time.offset();
                        (
                            jiff::tz::TimeZone::fixed(offset),
                            utc_offset_description(offset),
                        )
                    }
                    (None, None) => {
                        tracing::warn!(
                            "{} does not store the recording's timezone; showing times of day \
                            in this computer's timezone.",
                            opt.input.display()
                        );
                        (jiff::tz::TimeZone::system(), LOCAL_DESCRIPTION.to_string())
                    }
                }
            }
            DisplayTimezone::Local => (jiff::tz::TimeZone::system(), LOCAL_DESCRIPTION.to_string()),
            DisplayTimezone::Utc => (jiff::tz::TimeZone::UTC, "in UTC".to_string()),
            DisplayTimezone::Named(tz) => (tz.clone(), named_timezone_description(tz)),
            DisplayTimezone::Fixed(offset) => (
                jiff::tz::TimeZone::fixed(*offset),
                utc_offset_description(*offset),
            ),
        };
        writeln!(out, "Times of day are {description}.")?;
        frame_by_frame::write_frame_by_frame(&mut archive, &tz, out)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::DisplayTimezone;

    #[test]
    fn parse_display_timezone() -> anyhow::Result<()> {
        let parse = |s: &str| s.parse::<DisplayTimezone>();
        assert_eq!(parse("file"), Ok(DisplayTimezone::File));
        assert_eq!(parse("local"), Ok(DisplayTimezone::Local));
        assert_eq!(parse("UTC"), Ok(DisplayTimezone::Utc));
        let plus2 = jiff::tz::Offset::from_seconds(2 * 3600)?;
        assert_eq!(parse("+02:00"), Ok(DisplayTimezone::Fixed(plus2)));
        let minus530 = jiff::tz::Offset::from_seconds(-(5 * 3600 + 30 * 60))?;
        assert_eq!(parse("-0530"), Ok(DisplayTimezone::Fixed(minus530)));
        assert_eq!(super::display_utc_offset(minus530), "-05:30");
        assert_eq!(super::display_utc_offset(plus2), "+02:00");
        assert_eq!(parse("-05:30"), Ok(DisplayTimezone::Fixed(minus530)));
        let berlin = jiff::tz::TimeZone::get("Europe/Berlin")?;
        assert_eq!(parse("Europe/Berlin"), Ok(DisplayTimezone::Named(berlin)));
        let err = parse("Mars/Olympus").unwrap_err();
        assert!(err.contains("`Mars/Olympus`"), "{err}");
        Ok(())
    }

    #[test]
    fn recording_timezone_must_agree_with_utc_offset() -> anyhow::Result<()> {
        use super::recording_timezone;
        let parse = |s: &str| -> jiff::ZonedDateTime {
            let ts: jiff::Timestamp = s.parse().unwrap();
            let offset = jiff::fmt::temporal::Pieces::parse(s)
                .unwrap()
                .to_numeric_offset()
                .unwrap();
            ts.to_zoned_datetime(jiff::tz::TimeZone::fixed(offset))
        };
        let winter = parse("2020-11-04T17:41:58+01:00");

        let tz = recording_timezone(Some("Europe/Berlin"), Some(&winter)).unwrap();
        assert_eq!(tz.iana_name(), Some("Europe/Berlin"));
        // This is what the name is for: a time after the change to daylight
        // saving time has the offset of that time, not of the recording start.
        let summer: jiff::Timestamp = "2021-06-01T12:00:00Z".parse()?;
        assert_eq!(tz.to_offset(summer).seconds(), 2 * 3600);

        // A name which disagrees with the stored offset, or is not known
        // here, is not used.
        assert!(recording_timezone(Some("America/New_York"), Some(&winter)).is_none());
        assert!(recording_timezone(Some("Mars/Olympus"), Some(&winter)).is_none());
        assert!(recording_timezone(None, Some(&winter)).is_none());
        assert!(recording_timezone(Some("Europe/Berlin"), None).is_none());
        Ok(())
    }
}
