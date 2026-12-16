// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CBOR codec for tokio streams.
//!
//! This module provides a codec for encoding and decoding CBOR packets
//! in tokio-based network streams.

use crate::FlydraRawUdpPacket;
use tokio_util::codec::{Decoder, Encoder};

/// CBOR codec for FlydraRawUdpPacket encoding and decoding.
///
/// This codec handles CBOR serialization of UDP packets containing
/// feature detection data from cameras in the Flydra tracking system.
#[derive(Default)]
pub struct CborPacketCodec {
    buffered_results: std::collections::VecDeque<FlydraRawUdpPacket>,
}

impl Decoder for CborPacketCodec {
    type Item = FlydraRawUdpPacket;
    type Error = std::io::Error;

    fn decode(
        &mut self,
        buf: &mut bytes::BytesMut,
    ) -> std::result::Result<Option<Self::Item>, Self::Error> {
        // TODO: FIXME: This assumes that boundaries of buf fall on decode boundaries.

        // Parse all available input data.
        let available = buf.split();
        let deserializer = cbor2::de::Deserializer::from_slice(&available[..]);

        // early return on error
        let new_results: Result<Vec<FlydraRawUdpPacket>, cbor2::de::Error> =
            deserializer.into_iter().collect();
        let new_results = match new_results {
            Ok(v) => v,
            Err(e) => {
                return Err(std::io::Error::other(format!("CBOR error: {e}")));
            }
        };

        self.buffered_results.extend(new_results);

        Ok(self.buffered_results.pop_front())
    }
}

impl Encoder<FlydraRawUdpPacket> for CborPacketCodec {
    type Error = std::io::Error;

    fn encode(
        &mut self,
        item: FlydraRawUdpPacket,
        dest: &mut bytes::BytesMut,
    ) -> std::io::Result<()> {
        let item_bytes = cbor2::to_vec(&item).map_err(std::io::Error::other)?;
        dest.extend(item_bytes); // If dest does not have enough capacity, it is resized first.
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        FlydraFloatTimestampLocal, FlydraRawUdpPacket, FlydraRawUdpPoint, HostClock, Triggerbox,
    };

    #[test]
    fn cbor_decoder() {
        use bytes::{BufMut, BytesMut};

        let p1 = make_test_packet(1);
        let p1_bytes = cbor2::to_vec(&p1).unwrap();

        let p2 = make_test_packet(2);
        let p2_bytes = cbor2::to_vec(&p2).unwrap();

        let p1234 = make_test_packet(1234);
        let p1234_bytes = cbor2::to_vec(&p1234).unwrap();

        let mut codec = CborPacketCodec::default();
        let buf = &mut BytesMut::new();
        buf.reserve(2000);
        buf.put_slice(&p1_bytes);
        buf.put_slice(&p2_bytes);
        buf.put_slice(&p1234_bytes);

        assert_eq!(p1, codec.decode(buf).unwrap().unwrap());
        assert_eq!(p2, codec.decode(buf).unwrap().unwrap());
        assert_eq!(p1234, codec.decode(buf).unwrap().unwrap());
        assert_eq!(None, codec.decode(buf).unwrap());
        assert_eq!(None, codec.decode_eof(buf).unwrap());
        let p2_bytes = cbor2::to_vec(&p2).unwrap();
        buf.put_slice(&p2_bytes);
        assert_eq!(p2, codec.decode(buf).unwrap().unwrap());
        assert_eq!(None, codec.decode(buf).unwrap());
        assert_eq!(None, codec.decode_eof(buf).unwrap());
    }

    #[test]
    fn cbor_roundtrip() {
        use bytes::BytesMut;

        let p1234 = make_test_packet(1234);

        let mut codec = CborPacketCodec::default();
        let mut buf = BytesMut::new();

        codec.encode(p1234.clone(), &mut buf).unwrap();
        assert_eq!(p1234, codec.decode(&mut buf).unwrap().unwrap());
    }

    /// `make_test_packet(42)` as Strand Camera 1.0.0-rc.6 sent it, encoded by
    /// `serde_cbor` 0.11 with the "self-described CBOR" tag in front.
    const DATAGRAM_FROM_1_0_0_RC_6: &str = "
        d9d9f7a76863616d5f6e616d656663616d5f69646974696d657374616d70fb40
        28ae147ae147ae7163616d5f72656365697665645f74696d65fb405edd2f1a9f
        be77706465766963655f74696d657374616d701a0001e24068626c6f636b5f69
        641a000f12066b6672616d656e756d626572182a66706f696e747380";

    /// The bytes written as hexadecimal digits, with any whitespace between them.
    fn unhex(hex: &str) -> Vec<u8> {
        let digits: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        digits
            .chunks(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    #[test]
    fn decodes_datagram_from_1_0_0_rc_6() {
        use bytes::BytesMut;

        let datagram = unhex(DATAGRAM_FROM_1_0_0_RC_6);
        let mut codec = CborPacketCodec::default();

        let mut buf = BytesMut::from(&datagram[..]);
        assert_eq!(
            make_test_packet(42),
            codec.decode(&mut buf).unwrap().unwrap()
        );
        assert_eq!(None, codec.decode(&mut buf).unwrap());

        // Without the tag, the codec encodes the packet to the same bytes.
        let mut buf = BytesMut::new();
        codec.encode(make_test_packet(42), &mut buf).unwrap();
        assert_eq!(buf[..], datagram[3..]);

        // A datagram which is cut short is an error, not a packet.
        let mut buf = BytesMut::from(&datagram[..datagram.len() - 1]);
        assert!(codec.decode(&mut buf).is_err());
    }

    fn make_test_packet(framenumber: i32) -> FlydraRawUdpPacket {
        let cam_name = "cam_id".to_string();
        let timestamp = 12.34;
        let timestamp = Some(FlydraFloatTimestampLocal::<Triggerbox>::from_f64(timestamp));

        let cam_received_time = FlydraFloatTimestampLocal::<HostClock>::from_f64(123.456);
        let device_timestamp = Some(123456);
        let block_id = Some(987654);

        let points: Vec<FlydraRawUdpPoint> = vec![];

        FlydraRawUdpPacket {
            cam_name,
            timestamp,
            cam_received_time,
            device_timestamp,
            block_id,
            framenumber,
            points,
        }
    }
}
