// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{path::Path, process::Command};

/// A small MP4 file committed for `frame-source`'s tests.
const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../frame-source/tests/data/bframes.mp4"
);

/// The names in `dir`, sorted.
fn names_in(dir: &Path) -> std::io::Result<Vec<std::ffi::OsString>> {
    let mut names = std::fs::read_dir(dir)?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<std::io::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

fn video2rrd(input: impl AsRef<Path>, output: &Path) -> std::io::Result<std::process::ExitStatus> {
    Command::new(env!("CARGO_BIN_EXE_video2rrd"))
        .args(["--no-progress", "--start-time", "2026-01-01T00:00:00Z"])
        .arg("--input")
        .arg(input.as_ref())
        .arg("--output")
        .arg(output)
        .status()
}

/// The recording is written under a temporary name beside its output and
/// moved into place once Rerun has flushed and closed it.
#[test]
fn recording_appears_at_its_output() -> eyre::Result<()> {
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("movie.rrd");

    assert!(video2rrd(FIXTURE, &output)?.success());
    assert_eq!(names_in(dir.path())?, ["movie.rrd"]);
    // An RRD file starts with this marker. A file which was moved into place
    // before Rerun wrote to it would be empty.
    assert!(std::fs::read(&output)?.starts_with(b"RRF2"));
    Ok(())
}

/// A run which fails leaves nothing behind.
#[test]
fn failed_recording_leaves_nothing() -> eyre::Result<()> {
    let dir = tempfile::tempdir()?;
    let not_a_movie = dir.path().join("input.mp4");
    std::fs::write(&not_a_movie, "this is not an MP4 file")?;

    let output = dir.path().join("movie.rrd");
    assert!(!video2rrd(&not_a_movie, &output)?.success());
    assert_eq!(names_in(dir.path())?, ["input.mp4"]);
    Ok(())
}
