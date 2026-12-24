// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use eyre::Result;

/// What the `braid` executables log if the `RUST_LOG` environment variable is
/// not set.
pub const DEFAULT_LOG_FILTER: &str = "braid=info,flydra2=info,braid_run=info,strand_cam=info,flydra_feature_detector=info,flydra1_triggerbox=info,warn";

/// One-time process setup shared by the `braid` executables: load a `.env`
/// file into the environment.
///
/// # Safety
///
/// This modifies the process environment through `dotenv`. That is sound only
/// while no other thread exists which could read or write the environment, so
/// call this first thing in `main`: before starting an async runtime and
/// before spawning any thread.
pub unsafe fn braid_start(_name: &str) -> Result<()> {
    dotenv::dotenv().ok();
    Ok(())
}
