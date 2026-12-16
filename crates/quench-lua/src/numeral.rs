//! The numeral grammar for text conversion (`tonumber`) on the runtime's staged scanner. The
//! transition table is the front end's, so both readings of a numeral agree.

use quench_lua_syntax::numeral::{
    ACCEPTING, COLUMNS, EXP, EXP_SIGN, HEX, INTEGER, POWER, PREFIX, SIGN, ZERO,
};
use quench_runtime::staged::host_rows::{Grammar, NumberGrammar};

pub(crate) static NUMERAL: NumberGrammar = NumberGrammar::new(
    Grammar::new(ACCEPTING, COLUMNS),
    SIGN,
    [ZERO, INTEGER],
    PREFIX,
    HEX,
    [EXP, EXP_SIGN, POWER],
);

#[cfg(test)]
mod tests {
    use super::NUMERAL;
    use quench_lua_syntax::ast::{Block, Expr, Stmt};
    use quench_runtime::staged::host_rows::ParsedNumber;
    use quench_runtime::staged::{Concrete, value_encoding::ValueLayout};

    fn check(text: &str, expected: Option<Option<i64>>) {
        let mut stage = Concrete::new();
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
        let mut stage = Concrete::new();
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

    /// The literal `text` as the front end reads it, if it is one numeral.
    fn literal_value(text: &str) -> Option<ParsedNumber> {
        let block: Block = quench_lua_syntax::parse_chunk(format!("return {text}").as_bytes()).ok()?;
        match block.stmts.as_slice() {
            [Stmt::Return { values, .. }] => match values.as_slice() {
                [Expr::Int(n, _)] => Some(ParsedNumber::Int(*n)),
                [Expr::Float(x, _)] => Some(ParsedNumber::Float(*x)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Asserts that the front end and the runtime read `text` as the same numeral.
    fn assert_literal_matches_runtime(text: &str) {
        let (expected, len) = NUMERAL
            .scan_number(text.as_bytes(), Some(b".."))
            .unwrap_or_else(|| panic!("{text} is a numeral"));
        assert_eq!(len, text.len(), "{text}");
        let actual = literal_value(text).unwrap_or_else(|| panic!("{text} parses"));
        match (expected, actual) {
            (ParsedNumber::Int(a), ParsedNumber::Int(b)) => assert_eq!(a, b, "{text}"),
            (ParsedNumber::Float(a), ParsedNumber::Float(b)) => {
                assert_eq!(a.to_bits(), b.to_bits(), "{text}")
            }
            _ => panic!("{text}: integer and float readings differ"),
        }
    }

    #[test]
    fn decimal_literals_match_runtime_conversion() {
        for text in [
            "0", "00017", "9223372036854775807", "9223372036854775808", "1e400", "1e-400",
            "4.9e-324", "2.4703282292062327e-324", "0.1", "1.", ".5", "1.e5", "1e1000000000000000000000",
        ] {
            assert_literal_matches_runtime(text);
        }
    }

    #[test]
    fn hexadecimal_literals_match_runtime_conversion() {
        for text in [
            "0x0", "0xFFFFFFFFFFFFFFFFFF", "0x8000000000000000", "0xA.8P1", "0x1p-1074",
            "0x1p-1075", "0x1.fffffffffffff8p0", "0x1.00000000000008p0", "0x1.000000000000081p0",
            "0x1.fffffffffffff8p1023", "0x1p1024", "0x123456789abcdef012345p-20",
            "0x.0000000000000001p-1000", "0x.8", "0x0.01", "0x1P0", "0x1e2", "0x1E",
            "0x1p1000000000000000000000000", "0x1p-100000000000000000000000",
        ] {
            assert_literal_matches_runtime(text);
        }
    }
}
