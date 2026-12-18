use super::utf16_lossy;

#[test]
fn matches_the_standard_conversion() {
    let samples: [&[u16]; 6] = [
        &[],
        &[0x61, 0x62],
        &[0x61, 0xE9, 0x62],
        &[0xD83D, 0xDE00, 0x61],
        &[0x61, 0xD800, 0x62, 0xDC00, 0xD83D],
        &[0xD83D],
    ];
    for units in samples {
        assert_eq!(utf16_lossy(units), String::from_utf16_lossy(units));
    }
    let long: Vec<u16> = (0..200u16)
        .map(|i| match i % 17 {
            0 => 0xD83D,
            1 => 0xDE00,
            n => 0x41 + n,
        })
        .collect();
    assert_eq!(utf16_lossy(&long), String::from_utf16_lossy(&long));
}

#[test]
fn ascii_runs_across_chunk_boundaries() {
    for split in [0usize, 1, 15, 16, 17, 31, 32, 33, 47] {
        let mut units: Vec<u16> = (0..64u16).map(|i| 0x41 + i % 26).collect();
        units[split] = 0x00E9;
        assert_eq!(utf16_lossy(&units), String::from_utf16_lossy(&units));
        units[split] = 0xD83D;
        assert_eq!(utf16_lossy(&units), String::from_utf16_lossy(&units));
        units.truncate(split + 1);
        assert_eq!(utf16_lossy(&units), String::from_utf16_lossy(&units));
    }
    let ascii: Vec<u16> = (0..100u16).map(|i| 0x20 + i % 90).collect();
    assert_eq!(utf16_lossy(&ascii), String::from_utf16_lossy(&ascii));
}
