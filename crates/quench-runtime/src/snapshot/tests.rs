use super::*;

#[test]
fn word_span_is_admitted_before_iteration() {
    let words = [0, 1, 0x0102_0304, u32::MAX];
    let mut writer = Writer::new();
    writer.u8(1); // The word payload need not be aligned.
    writer.u32s(&words);
    writer.u32s(&[]);
    let bytes = writer.finish();
    let mut reader = Reader::new(&bytes, None).unwrap();
    assert_eq!(reader.u8().unwrap(), 1);
    let mut span = reader.u32_iter().unwrap();
    assert_eq!(span.len(), words.len());
    assert_eq!(span.next(), Some(words[0]));
    assert_eq!(span.len(), words.len() - 1);
    assert_eq!(span.collect::<Vec<_>>(), words[1..]);
    assert_eq!(reader.u32_iter().unwrap().len(), 0);
    reader.finish().unwrap();

    for available in 0..size_of_val(&words) {
        let mut writer = Writer::new();
        writer.u32(words.len() as u32);
        for _ in 0..available {
            writer.u8(0);
        }
        let bytes = writer.finish();
        assert!(Reader::new(&bytes, None).unwrap().u32_iter().is_err());
    }
}

#[test]
fn value_spans_preserve_bits_and_reject_truncation_before_decoding() {
    let bits = [
        0,
        (-0.0_f64).to_bits(),
        f64::INFINITY.to_bits(),
        f64::NAN.to_bits(),
        u64::MAX,
    ];
    let values = bits.map(crate::value::Value::from_bits);
    let mut writer = Writer::new();
    writer.u8(1); // Exercise an unaligned payload.
    writer.values(&values);
    writer.values(&[]);
    let bytes = writer.finish();
    let mut reader = Reader::new(&bytes, None).unwrap();
    assert_eq!(reader.u8().unwrap(), 1);
    assert_eq!(
        reader
            .values()
            .unwrap()
            .iter()
            .map(|value| value.to_bits())
            .collect::<Vec<_>>(),
        bits
    );
    assert!(reader.values().unwrap().is_empty());
    reader.finish().unwrap();
    for available in 0..size_of_val(&bits) {
        let mut writer = Writer::new();
        writer.len(bits.len());
        for _ in 0..available {
            writer.u8(0);
        }
        let bytes = writer.finish();
        assert!(Reader::new(&bytes, None).unwrap().values().is_err());
    }
}

#[test]
fn word_spans_release_only_preceding_bytes() {
    let mut bytes = vec![0; RELEASE_STRIDE];
    bytes.extend_from_slice(&1_u32.to_le_bytes());
    bytes.extend_from_slice(&u64::MAX.to_le_bytes());
    let mut wire = WireReader::new(&bytes);
    wire.seek(RELEASE_STRIDE);
    let mut reader = Reader {
        wire,
        released: 0,
        release: Some(|read| assert!(!read.is_empty())),
        heap: None,
    };
    assert_eq!(reader.values().unwrap()[0].to_bits(), u64::MAX);
    assert_eq!(reader.released, RELEASE_STRIDE);
    reader.finish().unwrap();
}

#[test]
fn large_value_spans_release_completed_batches() {
    let values =
        vec![crate::value::Value::from_bits(u64::MAX); RELEASE_STRIDE / size_of::<u64>() * 3 + 1];
    let mut writer = Writer::new();
    writer.values(&values);
    let bytes = writer.finish();
    let mut reader = Reader::new(
        &bytes,
        Some(|read| assert!(read.len() <= RELEASE_STRIDE * 2)),
    )
    .unwrap();
    let restored = reader.values().unwrap();
    assert_eq!(restored.len(), values.len());
    assert!(restored.iter().all(|value| value.to_bits() == u64::MAX));
    assert_eq!(reader.wire.position() - reader.released, size_of::<u64>());
    reader.finish().unwrap();
}

#[test]
fn batched_flags_match_scalar_encoding_and_reject_invalid_bytes() {
    const FLAGS: usize = 4;
    for bits in 0..(1 << FLAGS) {
        let expected = std::array::from_fn::<_, FLAGS, _>(|i| bits & (1 << i) != 0);
        let mut writer = Writer::new();
        for flag in expected {
            writer.bool(flag);
        }
        let bytes = writer.finish();
        let mut reader = Reader::new(&bytes, None).unwrap();
        assert_eq!(reader.flag_bits::<FLAGS>().unwrap(), bits as u8);
        reader.finish().unwrap();
    }
    for position in 0..FLAGS {
        for invalid in 2..=u8::MAX {
            let mut writer = Writer::new();
            for i in 0..FLAGS {
                writer.u8(if i == position { invalid } else { 0 });
            }
            let bytes = writer.finish();
            assert_eq!(
                Reader::new(&bytes, None).unwrap().flag_bits::<FLAGS>(),
                Err(SnapshotError("invalid snapshot flag".into()))
            );
        }
    }
    for length in 0..FLAGS {
        let mut writer = Writer::new();
        for _ in 0..length {
            writer.bool(false);
        }
        let bytes = writer.finish();
        assert_eq!(
            Reader::new(&bytes, None).unwrap().flag_bits::<FLAGS>(),
            Err(SnapshotError("truncated snapshot".into()))
        );
    }
}

#[test]
fn batched_flags_cross_the_release_boundary() {
    let mut bytes = vec![0; RELEASE_STRIDE];
    bytes.extend_from_slice(&[0, 1, 0, 1]);
    let mut wire = WireReader::new(&bytes);
    wire.seek(RELEASE_STRIDE);
    let mut reader = Reader {
        wire,
        released: 0,
        release: Some(|read| assert!(!read.is_empty())),
        heap: None,
    };
    assert_eq!(reader.flag_bits::<4>().unwrap(), 0b1010);
    assert_eq!(reader.released, RELEASE_STRIDE);
    reader.finish().unwrap();
}
