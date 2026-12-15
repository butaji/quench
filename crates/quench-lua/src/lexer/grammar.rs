//! Lua numeral transitions. Decimal and hexadecimal fractions share the
//! exponent suffix once the correct marker has been consumed.
use quench_runtime::staged::host_rows::{Grammar, NumberGrammar};

const START: u64 = 0;
const SIGN: u64 = 1;
const ZERO: u64 = 2;
const INTEGER: u64 = 3;
const POINT: u64 = 4;
const FRACTION: u64 = 5;
const EXP: u64 = 6;
const EXP_SIGN: u64 = 7;
const POWER: u64 = 8;
const PREFIX: u64 = 9;
const HEX: u64 = 10;
const HEX_POINT: u64 = 11;
const HEX_FRACTION: u64 = 12;
const END: u64 = Grammar::END;

const COMPLETE: &[u64] = &[ZERO, INTEGER, FRACTION, POWER, HEX, HEX_FRACTION, END];

const fn terminal() -> (u64, u64) {
    let mut accepted = 0;
    let mut edges = [(START, START); COMPLETE.len() + 1];
    let mut i = 0;
    while i < COMPLETE.len() {
        let state = COMPLETE[i];
        accepted |= 1 << state;
        edges[i + 1] = (state, END);
        i += 1;
    }
    (accepted, Grammar::column(&edges))
}

const fn digit(first: u64) -> u64 {
    Grammar::column(&[
        (START, first),
        (SIGN, first),
        (ZERO, INTEGER),
        (INTEGER, INTEGER),
        (POINT, FRACTION),
        (FRACTION, FRACTION),
        (EXP, POWER),
        (EXP_SIGN, POWER),
        (POWER, POWER),
        (PREFIX, HEX),
        (HEX, HEX),
        (HEX_POINT, HEX_FRACTION),
        (HEX_FRACTION, HEX_FRACTION),
    ])
}

const SPACE: u64 = terminal().1;
const POLARITY: u64 = Grammar::column(&[(START, SIGN), (EXP, EXP_SIGN)]);
const RADIX: u64 = Grammar::column(&[(ZERO, PREFIX)]);
const DOT: u64 = Grammar::column(&[
    (START, POINT),
    (SIGN, POINT),
    (ZERO, FRACTION),
    (INTEGER, FRACTION),
    (PREFIX, HEX_POINT),
    (HEX, HEX_FRACTION),
]);
const BINARY_EXP: u64 = Grammar::column(&[(HEX, EXP), (HEX_FRACTION, EXP)]);
const LETTER: u64 = Grammar::column(&[
    (PREFIX, HEX),
    (HEX, HEX),
    (HEX_POINT, HEX_FRACTION),
    (HEX_FRACTION, HEX_FRACTION),
]);
// E is both the decimal exponent marker and a hexadecimal digit.
const DECIMAL_EXP: u64 = LETTER & Grammar::column(&[(ZERO, EXP), (INTEGER, EXP), (FRACTION, EXP)]);

const SYNTAX: Grammar = Grammar::new(
    terminal().0,
    &[
        (b'\t', b'\r', SPACE),
        (b' ', b' ', SPACE),
        (b'+', b'+', POLARITY),
        (b'-', b'-', POLARITY),
        (b'0', b'0', digit(ZERO)),
        (b'1', b'9', digit(INTEGER)),
        (b'.', b'.', DOT),
        (b'x', b'x', RADIX),
        (b'X', b'X', RADIX),
        (b'a', b'f', LETTER),
        (b'A', b'F', LETTER),
        (b'e', b'e', DECIMAL_EXP),
        (b'E', b'E', DECIMAL_EXP),
        (b'p', b'p', BINARY_EXP),
        (b'P', b'P', BINARY_EXP),
    ],
);

pub(crate) static NUMERAL: NumberGrammar =
    NumberGrammar::new(SYNTAX, SIGN, [ZERO, INTEGER], PREFIX, HEX, [EXP, EXP_SIGN, POWER]);

#[cfg(test)]
mod tests {
    use super::NUMERAL;
    use quench_runtime::staged::{Concrete, value_encoding::ValueLayout};

    fn check(text: &str, expected: Option<Option<i64>>) {
        let mut stage = Concrete::new(std::ptr::null());
        let header = ValueLayout::string_length_word(text.len() as u64, !text.is_ascii());
        let mut storage = header.to_ne_bytes().to_vec();
        storage.extend_from_slice(text.as_bytes());
        let word = storage.as_ptr() as u64;
        let mut result = None;
        let class = NUMERAL.with_integer(
            &mut stage,
            word,
            0,
            |_| 1,
            |_, bits| {
                result = Some(bits as i64);
                2
            },
        );
        assert_eq!((class != 0).then_some(result), expected, "{text}");
        assert_eq!(
            NUMERAL.syntax.recognizes(&mut stage, word),
            expected.is_some()
        );
        assert_eq!(
            NUMERAL.scan_integer(text.as_bytes(), None).map(|x| x.1),
            expected
        );
    }

    #[test]
    fn number_payloads_agree_across_token_and_word_edges() {
        for (text, n) in [
            ("0", 0),
            ("\t -00017  ", -17),
            ("+9223372036854775807", i64::MAX),
            ("-9223372036854775808", i64::MIN),
            ("0XfFffFffFffffFFFF", -1),
            ("-0x10000000000000001", -1),
            ("0xFe", 254),
        ] {
            check(text, Some(Some(n)));
        }
        for text in [
            "9223372036854775808",
            "-9223372036854775809",
            "18446744073709551616",
            "1e-9",
            "-0.0",
            ".25",
            "0x1.4p-3",
            "0x1P0",
        ] {
            check(text, Some(None));
        }
        for text in ["", "  ", "1e", "0x", "0xg", "1 2", "1\0", "1é", "+-1"] {
            check(text, None);
        }
    }

    #[test]
    fn absent_text_does_not_read_a_header_or_deliver_a_payload() {
        let mut stage = Concrete::new(std::ptr::null());
        for absent in [0, ValueLayout::UNDEFINED_WORD as u64] {
            assert_eq!(
                NUMERAL.with_integer(
                    &mut stage,
                    absent,
                    7,
                    |_| panic!("float"),
                    |_, _| panic!("integer")
                ),
                7
            );
        }
    }
}
