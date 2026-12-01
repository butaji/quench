use super::*;

const VARIATION_SELECTOR_16: u32 = 0xFE0F;
const COMBINING_ENCLOSING_KEYCAP: u32 = 0x20E3;

/// Widths of the keycap sequences (`#`, `*`, or a digit, then U+FE0F U+20E3) that match at `position`.
pub(super) fn keycap_sequence_widths(input: &[Unit], position: usize) -> Vec<usize> {
    let mut sequences: Vec<[u32; KEYCAP_SEQUENCE_UNITS]> = vec![
        [
            b'#' as u32,
            VARIATION_SELECTOR_16,
            COMBINING_ENCLOSING_KEYCAP,
        ],
        [
            b'*' as u32,
            VARIATION_SELECTOR_16,
            COMBINING_ENCLOSING_KEYCAP,
        ],
    ];
    sequences.extend((b'0'..=b'9').map(|digit| {
        [
            u32::from(digit),
            VARIATION_SELECTOR_16,
            COMBINING_ENCLOSING_KEYCAP,
        ]
    }));
    sequences
        .into_iter()
        .filter(|expected| {
            input
                .get(position..position + expected.len())
                .is_some_and(|actual| {
                    actual
                        .iter()
                        .zip(expected)
                        .all(|(actual, expected)| actual.value == *expected)
                })
        })
        .map(|expected| expected.len())
        .collect()
}
