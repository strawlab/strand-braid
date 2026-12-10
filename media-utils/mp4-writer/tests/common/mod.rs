// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Read an MP4 file with the `mp4-atom` crate.
//!
//! `mp4-atom` shares no code with the `mp4` crate which `mp4-writer` writes
//! with. A test which reads a file back with the `mp4` crate cannot see a
//! mistake made the same way in its writer and its reader; a test which reads
//! it with `mp4-atom` can.

use mp4_atom::{Any, Decode, Moov, Trak};

/// Parse a complete MP4 file with `mp4-atom`.
///
/// Returns the `moov` box and, for each `mdat` box, the offset in the file of
/// its payload and the length of that. Panics if `mp4-atom` cannot read the
/// file, or does not know one of its top-level boxes.
pub fn parse_independently(data: &[u8]) -> (Moov, Vec<(u64, u64)>) {
    let mut buf = data;
    let mut moov = None;
    let mut mdat_payloads = Vec::new();
    while !buf.is_empty() {
        let atom = Any::decode(&mut buf).expect("mp4-atom cannot read a top-level box");
        // `buf` now starts just after the box.
        let end = (data.len() - buf.len()) as u64;
        match atom {
            Any::Moov(this) => {
                assert!(moov.is_none(), "more than one moov box");
                moov = Some(this);
            }
            Any::Mdat(mdat) => {
                let len = mdat.data.len() as u64;
                mdat_payloads.push((end - len, len));
            }
            Any::Unknown(kind, _) => panic!("unknown top-level box {kind:?}"),
            _ => {}
        }
    }
    (moov.expect("no moov box"), mdat_payloads)
}

/// The only track of the file.
pub fn only_track(moov: &Moov) -> &Trak {
    assert_eq!(moov.trak.len(), 1, "expected exactly one track");
    &moov.trak[0]
}
