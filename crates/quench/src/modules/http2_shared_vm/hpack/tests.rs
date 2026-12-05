//! HPACK unit tests: the RFC 7541 examples, encoder/decoder round trips and malformed blocks.

use super::*;

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        sensitive: false,
    }
}

#[test]
fn decodes_rfc_request_examples_with_huffman() {
    // RFC 7541 C.4.1 and C.4.2.
    let mut decoder = Decoder::new();
    let first = [
        0x82, 0x86, 0x84, 0x41, 0x8c, 0xf1, 0xe3, 0xc2, 0xe5, 0xf2, 0x3a, 0x6b, 0xa0, 0xab, 0x90,
        0xf4, 0xff,
    ];
    assert_eq!(
        decoder.decode(&first).unwrap(),
        vec![
            field(":method", "GET"),
            field(":scheme", "http"),
            field(":path", "/"),
            field(":authority", "www.example.com"),
        ]
    );
    let second = [
        0x82, 0x86, 0x84, 0xbe, 0x58, 0x86, 0xa8, 0xeb, 0x10, 0x64, 0x9c, 0xbf,
    ];
    assert_eq!(
        decoder.decode(&second).unwrap(),
        vec![
            field(":method", "GET"),
            field(":scheme", "http"),
            field(":path", "/"),
            field(":authority", "www.example.com"),
            field("cache-control", "no-cache"),
        ]
    );
    assert_eq!(decoder.table_size(), 110);
}

#[test]
fn encoder_round_trips_through_decoder() {
    let mut encoder = Encoder::new();
    let mut decoder = Decoder::new();
    let fields = vec![
        field(":status", "200"),
        field("content-type", "text/plain"),
        Field {
            name: b"x-secret".to_vec(),
            value: b"v".to_vec(),
            sensitive: true,
        },
        field("authorization", "token"),
        field("x-long", &"a".repeat(300)),
    ];
    for _ in 0..3 {
        let block = encoder.encode(&fields);
        let decoded = decoder.decode(&block).unwrap();
        assert_eq!(decoded[..3], fields[..3]);
        assert!(decoded[3].sensitive);
        assert_eq!(decoded[4], fields[4]);
    }
    encoder.set_peer_limit(0);
    let block = encoder.encode(&fields);
    assert_eq!(decoder.decode(&block).unwrap()[1], fields[1]);
    assert_eq!(decoder.table_size(), 0);
}

#[test]
fn rejects_truncated_blocks() {
    let mut decoder = Decoder::new();
    assert_eq!(decoder.decode(&[0x41, 0x8c, 0xf1]), Err(CompressionError));
    assert_eq!(decoder.decode(&[0xff]), Err(CompressionError));
    assert_eq!(decoder.decode(&[0x80]), Err(CompressionError));
}
