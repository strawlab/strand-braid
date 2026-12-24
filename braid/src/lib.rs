// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

/// What the `braid` executables log if the `RUST_LOG` environment variable is
/// not set.
pub const DEFAULT_LOG_FILTER: &str = "braid=info,flydra2=info,braid_run=info,strand_cam=info,flydra_feature_detector=info,flydra1_triggerbox=info,warn";
