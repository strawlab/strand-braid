// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::process::Command;

#[test]
fn unrelated_files_are_declined_without_polluting_stdout() {
    let output = Command::new(env!("CARGO_BIN_EXE_rerun-importer-braidz"))
        .args([
            "Cargo.toml",
            "--recording-id",
            "requested",
            "--opened-application-id",
            "app",
            "--opened-recording-id",
            "active",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(66));
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}

#[test]
fn missing_recording_is_an_import_error() {
    let output = Command::new(env!("CARGO_BIN_EXE_rerun-importer-braidz"))
        .arg("missing.braidz")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing.braidz"));
}

#[test]
fn importer_streams_rrd_to_rerun() -> eyre::Result<()> {
    const FNAME: &str = "20201013_140707.braidz";
    const SHA256SUM: &str = "500b235c321b81ca27a442801e716ec3dd1f12488a60cc9c7d5781855e8d4424";
    let path = format!("scratch/{FNAME}");
    download_verify::download_verify(
        &format!("https://strawlab-cdn.com/assets/{FNAME}"),
        &path,
        &download_verify::Hash::Sha256(SHA256SUM.into()),
    )?;

    let output = Command::new(env!("CARGO_BIN_EXE_rerun-importer-braidz"))
        .arg(path)
        .args(["--application-id", "test", "--recording-id", "requested"])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.starts_with(b"RRF2"));
    Ok(())
}
