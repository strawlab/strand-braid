// Copyright 2017-2022 Brian Langenberger
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// http://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or http://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::io::Read;

use super::error::{Error as MatroskaError, Result};

use bitstream_io::BitRead;
type BitReader<R> = bitstream_io::BitReader<R, bitstream_io::BigEndian>;

pub(crate) fn read_element_id_size<R: Read>(reader: &mut R) -> Result<(u32, u64, u64)> {
    let mut r = BitReader::new(reader);
    let (id, id_len) = read_element_id(&mut r)?;
    let (size, size_len) = read_element_size(&mut r)?;
    Ok((id, size, id_len + size_len))
}

pub(crate) fn read_element_id<R: BitRead>(r: &mut R) -> Result<(u32, u64)> {
    match r.read_unary::<1>() {
        Ok(0) => r
            .read_var::<u32>(7)
            .map_err(MatroskaError::Io)
            .map(|u| (0b1000_0000 | u, 1)),
        Ok(1) => r
            .read_var::<u32>(6 + 8)
            .map_err(MatroskaError::Io)
            .map(|u| ((0b0100_0000 << 8) | u, 2)),
        Ok(2) => r
            .read_var::<u32>(5 + 16)
            .map_err(MatroskaError::Io)
            .map(|u| ((0b0010_0000 << 16) | u, 3)),
        Ok(3) => r
            .read_var::<u32>(4 + 24)
            .map_err(MatroskaError::Io)
            .map(|u| ((0b0001_0000 << 24) | u, 4)),
        Ok(_) => Err(MatroskaError::InvalidID),
        Err(err) => Err(MatroskaError::Io(err)),
    }
}

pub(crate) fn read_element_size<R: BitRead>(r: &mut R) -> Result<(u64, u64)> {
    match r.read_unary::<1>() {
        Ok(0) => r.read_var(7).map(|s| (s, 1)).map_err(MatroskaError::Io),
        Ok(1) => r.read_var(6 + 8).map(|s| (s, 2)).map_err(MatroskaError::Io),
        Ok(2) => r
            .read_var(5 + (2 * 8))
            .map(|s| (s, 3))
            .map_err(MatroskaError::Io),
        Ok(3) => r
            .read_var(4 + (3 * 8))
            .map(|s| (s, 4))
            .map_err(MatroskaError::Io),
        Ok(4) => r
            .read_var(3 + (4 * 8))
            .map(|s| (s, 5))
            .map_err(MatroskaError::Io),
        Ok(5) => r
            .read_var(2 + (5 * 8))
            .map(|s| (s, 6))
            .map_err(MatroskaError::Io),
        Ok(6) => r
            .read_var(1 + (6 * 8))
            .map(|s| (s, 7))
            .map_err(MatroskaError::Io),
        Ok(7) => r.read_var(7 * 8).map(|s| (s, 8)).map_err(MatroskaError::Io),
        Ok(_) => Err(MatroskaError::InvalidSize),
        Err(err) => Err(MatroskaError::Io(err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_markers_and_lengths() -> Result<()> {
        // An EBML ID includes its marker bit. A size excludes it.
        let mut input: &[u8] = &[
            0x1a, 0x45, 0xdf, 0xa3, 0x40, 0x81, // four-byte ID and size 129
            0xa3, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, // eight-byte size
        ];
        assert_eq!(read_element_id_size(&mut input)?, (0x1a45dfa3, 129, 6));
        assert_eq!(
            read_element_id_size(&mut input)?,
            (0xa3, 0x02030405060708, 9)
        );
        assert!(input.is_empty());
        Ok(())
    }

    #[test]
    fn truncated_size_is_an_io_error() {
        let mut input: &[u8] = &[0xa3, 0x40];
        assert!(matches!(
            read_element_id_size(&mut input),
            Err(MatroskaError::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof
        ));
    }
}
