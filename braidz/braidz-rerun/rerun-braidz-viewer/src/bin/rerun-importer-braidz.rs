// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{path::PathBuf, process::ExitCode};

use clap::Parser;
use eyre::{Result, WrapErr};

// Rerun's external importer protocol. Keep in sync with re_importer without
// depending on the built-in importers and their format-specific dependencies.
const INCOMPATIBLE: u8 = 66;

/// Convert a BRAIDZ recording to an RRD stream on stdout for Rerun.
#[derive(Parser)]
#[command(version)]
struct Args {
    path: PathBuf,
    #[arg(long)]
    application_id: Option<String>,
    #[arg(long)]
    recording_id: Option<String>,
    // A BRAIDZ file is a complete recording, independent of the active one.
    #[arg(long)]
    opened_application_id: Option<String>,
    #[arg(long)]
    opened_recording_id: Option<String>,
}

fn main() -> Result<ExitCode> {
    let args = Args::parse();
    if args.path.extension().is_none_or(|ext| ext != "braidz") || args.path.is_dir() {
        return Ok(INCOMPATIBLE.into());
    }

    // Rerun waits for exit before reading stderr. Avoid filling that pipe
    // with frame warnings. The converter records diagnostics in the RRD.
    let archive = braidz_parser::braidz_parse_path(&args.path)
        .wrap_err_with(|| format!("Opening {}", args.path.display()))?;
    let mut builder = re_sdk::RecordingStreamBuilder::new(re_sdk::ApplicationId::try_new(
        args.application_id.unwrap_or_else(|| "braidz-rerun".into()),
    )?)
    .enabled(true);
    if let Some(id) = args.recording_id {
        builder = builder.recording_id(id);
    }
    // Finish conversion before exposing data. Rerun chooses its initial
    // camera views from the first data it receives, and a parse failure
    // must not leave the user viewing a partial recording.
    let rec = braidz_rerun::braidz_into_rec(archive, builder.buffered()?, false)?.close();
    rec.stdout()?;
    rec.flush_blocking()
        .wrap_err("Sending recording to Rerun")?;
    Ok(ExitCode::SUCCESS)
}
