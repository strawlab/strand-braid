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

fn create_timelapse(
    input: impl AsRef<Path>,
    output: &Path,
) -> std::io::Result<std::process::ExitStatus> {
    Command::new(env!("CARGO_BIN_EXE_create-timelapse"))
        .args(["--interval", "1", "--input"])
        .arg(input.as_ref())
        .arg("--output")
        .arg(output)
        .status()
}

/// The timelapse is written under a temporary name beside its output and
/// moved into place when it is finished. Nothing calls back into the program
/// at the end of the input, so this checks that the move happens at all.
#[test]
fn timelapse_appears_at_its_output() -> eyre::Result<()> {
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("timelapse.mp4");

    assert!(create_timelapse(FIXTURE, &output)?.success());
    assert_eq!(names_in(dir.path())?, ["timelapse.mp4"]);
    let movie = std::fs::read(&output)?;
    assert!(!movie.is_empty());

    // An existing output is refused, and left as it was.
    assert!(!create_timelapse(FIXTURE, &output)?.success());
    assert_eq!(names_in(dir.path())?, ["timelapse.mp4"]);
    assert_eq!(std::fs::read(&output)?, movie);
    Ok(())
}

/// A run which fails leaves nothing behind.
#[test]
fn failed_timelapse_leaves_nothing() -> eyre::Result<()> {
    let dir = tempfile::tempdir()?;
    let not_a_movie = dir.path().join("input.mp4");
    std::fs::write(&not_a_movie, "this is not an MP4 file")?;

    let output = dir.path().join("timelapse.mp4");
    assert!(!create_timelapse(&not_a_movie, &output)?.success());
    assert_eq!(names_in(dir.path())?, ["input.mp4"]);
    Ok(())
}
