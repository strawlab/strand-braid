// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use clap::Parser;
use eyre::Result;

use strand_cam_offline_checkerboards::{Cli, run_cal};

fn main() -> Result<()> {
    env_tracing_logger::init_with_default("info");
    let cli = Cli::parse();
    run_cal(cli)?;
    Ok(())
}
