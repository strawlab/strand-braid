// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use braid_config_data::BraidConfig;
use clap::Parser;
use eyre::Result;

/// show the default configuration in TOML format
#[derive(Debug, Parser)]
#[command(author, version)]
struct BraidDefaultConfigCliArgs {}

fn main() -> Result<()> {
    env_tracing_logger::init_with_default(braid::DEFAULT_LOG_FILTER);

    let version = format!("{} (git {})", env!("CARGO_PKG_VERSION"), env!("GIT_HASH"));
    tracing::info!("{} {}", env!("CARGO_PKG_NAME"), version);

    let args = BraidDefaultConfigCliArgs::parse();
    tracing::debug!("{:?}", args);

    let cfg = BraidConfig::default();
    let buf = toml::to_string(&cfg)?;
    println!("{}", buf);

    Ok(())
}
