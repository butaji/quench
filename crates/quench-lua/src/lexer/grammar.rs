//! Lua numeral transitions. Decimal and hexadecimal fractions share the
//! exponent suffix once the correct marker has been consumed.
use quench_runtime::staged::host_rows::Grammar;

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

pub(crate) static NUMERAL: Grammar = Grammar {
    accepting: terminal().0,
    columns: &[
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
};
