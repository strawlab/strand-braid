// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use braid::braid_start;
use clap::Parser;
use eyre::{Result, WrapErr};

/// show the configuration, including defaults and overrides in TOML format
#[derive(Debug, Parser)]
#[command(author, version)]
struct BraidShowConfigCliArgs {
    /// Input configuration file
    config_file: std::path::PathBuf,
}

fn main() -> Result<()> {
    // SAFETY: This is the only thread: nothing has been started yet.
    unsafe { braid_start("show-config") }
        .with_context(|| "launching show-config command".to_string())?;

    env_tracing_logger::init_with_default(braid::DEFAULT_LOG_FILTER);

    let version = format!("{} (git {})", env!("CARGO_PKG_VERSION"), env!("GIT_HASH"));
    tracing::info!("{} {}", env!("CARGO_PKG_NAME"), version);

    let args = BraidShowConfigCliArgs::parse();
    tracing::debug!("{:?}", args);

    let cfg = braid_config_data::parse_config_file(&args.config_file).with_context(|| {
        format!(
            "While parsing configuration file {}",
            args.config_file.display()
        )
    })?;
    let buf = toml::to_string(&cfg)?;
    println!("{}", buf);
    Ok(())
}
