// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Clone, Debug)]
pub struct PylonExtra {
    pub block_id: u64,
    /// Time stamp from the clock of the camera, or `None` if there is none.
    pub device_timestamp: Option<u64>,
}

impl ci2::BackendData for PylonExtra {}
