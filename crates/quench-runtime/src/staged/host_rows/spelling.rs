//! The exact-number interpreter's decimal spelling, over a caller-owned
//! length-prefixed text record. The longest spelling is a signed scientific
//! mantissa followed by a signed three-digit exponent.
use crate::staged::{Stage, region::Region, wasm::Width};
use crate::wasm::integer::I64BinaryOperator as Op;
mod decimal;

const TEN: u64 = 10;
const SIGNIFICANT: u32 = 14;
const FIXED_FROM: i64 = -4;
use crate::staged::host_rows::SIGN;
const HEADER: u64 = size_of::<u64>() as u64;
const LENGTH: usize = SIGNIFICANT as usize + "-.e+000".len();
pub(in crate::staged) const BYTES: u32 = HEADER as u32 + LENGTH as u32;
const ACCESS: crate::staged::region::Access = Region::Frame.mutable();

fn mul<S: Stage>(s: &mut S, x: S::Word, y: S::Word) -> S::Word {
    s.operate(Op::Multiply, Width::I64, x, y)
}

fn div<S: Stage>(s: &mut S, x: S::Word, y: S::Word) -> S::Word {
    s.operate(Op::DivideUnsigned, Width::I64, x, y)
}

fn rem<S: Stage>(s: &mut S, x: S::Word, y: S::Word) -> S::Word {
    s.operate(Op::RemainderUnsigned, Width::I64, x, y)
}

fn put<S: Stage>(s: &mut S, at: S::Word, byte: S::Word) -> S::Word {
    s.store_u8(ACCESS, at, 0, byte);
    s.add_imm(at, 1u64)
}

fn literal<S: Stage>(s: &mut S, mut at: S::Word, text: &[u8]) -> S::Word {
    for &byte in text {
        let byte = s.constant(u64::from(byte));
        at = put(s, at, byte);
    }
    at
}

fn digit<S: Stage>(s: &mut S, at: S::Word, n: S::Word) -> S::Word {
    let byte = s.add_imm(n, u64::from(b'0'));
    put(s, at, byte)
}

fn magnitude<S: Stage>(s: &mut S, n: S::Word, minus: S::Cond) -> S::Word {
    let zero = s.constant(0);
    let negated = s.sub(zero, n);
    s.select(minus, negated, n)
}

/// Start at the minimum required width, then find the largest divisor
/// without ever multiplying a nineteen-digit value by ten.
fn unsigned<S: Stage>(s: &mut S, at: S::Word, n: S::Word, minimum: u64) -> S::Word {
    let ten = s.constant(TEN);
    let threshold = div(s, n, ten);
    let start = s.constant(minimum);
    let [first] = s.loop_words([start], |s, [d]| {
        let done = s.ult(threshold, d);
        let next = s.mul_imm(d, TEN);
        (s.not(done), [s.select(done, d, next)])
    });
    let [end, _, _] = s.loop_words([at, n, first], |s, [at, n, divisor]| {
        let head = div(s, n, divisor);
        let rest = rem(s, n, divisor);
        let next = div(s, divisor, ten);
        (s.ne_imm(next, 0u64), [digit(s, at, head), rest, next])
    });
    end
}

fn fraction<S: Stage>(s: &mut S, at: S::Word, digits: S::Word, point: S::Word) -> S::Word {
    let first = s.constant(TEN.pow(SIGNIFICANT - 1));
    let ten = s.constant(TEN);
    let one = s.constant(1);
    let [end, _, _, _] = s.loop_words([at, digits, first, point], |s, [at, n, d, places]| {
        let dot = s.eq_imm(places, 0u64);
        let at = s.choose(dot, |s| literal(s, at, b"."), |_| at);
        let head = div(s, n, d);
        let at = digit(s, at, head);
        let rest = rem(s, n, d);
        let next = div(s, d, ten);
        let nonzero = s.ne_imm(rest, 0u64);
        let fractional = s.ugt_imm(places, i64::MAX as u64);
        let whole = s.not(fractional);
        let more = s.ult(one, places);
        let required = s.all(whole, more);
        (
            s.any(nonzero, required),
            [at, rest, next, s.sub(places, one)],
        )
    });
    end
}

fn fixed<S: Stage>(s: &mut S, at: S::Word, decimal: decimal::Decimal<S::Word>) -> S::Word {
    let decimal::Decimal { digits, exponent } = decimal;
    let small = s.ugt_imm(exponent, i64::MAX as u64);
    let point = s.add_imm(exponent, 1u64);
    s.choose(
        small,
        |s| {
            let mut at = literal(s, at, b"0.");
            for n in 1..FIXED_FROM.unsigned_abs() {
                let zero = s.constant(0);
                let gap = s.sub(zero, point);
                let required = s.ugt_imm(gap, n - 1);
                at = s.choose(required, |s| literal(s, at, b"0"), |_| at);
            }
            let past = s.constant(u64::MAX);
            fraction(s, at, digits, past)
        },
        |s| {
            let end = fraction(s, at, digits, point);
            let size = s.sub(end, at);
            let integer = s.eq(size, point);
            s.choose(integer, |s| literal(s, end, b".0"), |_| end)
        },
    )
}

fn scientific<S: Stage>(s: &mut S, at: S::Word, decimal: decimal::Decimal<S::Word>) -> S::Word {
    let one = s.constant(1);
    let at = fraction(s, at, decimal.digits, one);
    let minus = s.ugt_imm(decimal.exponent, i64::MAX as u64);
    let at = s.choose(minus, |s| literal(s, at, b"e-"), |s| literal(s, at, b"e+"));
    let power = magnitude(s, decimal.exponent, minus);
    unsigned(s, at, power, TEN)
}

fn finite<S: Stage>(s: &mut S, at: S::Word, bits: S::Word) -> S::Word {
    let zero = s.eq_imm(bits, 0u64);
    s.choose(
        zero,
        |s| literal(s, at, b"0.0"),
        |s| {
            let decimal = decimal::decimal(s, bits);
            let shifted = s.add_imm(decimal.exponent, FIXED_FROM.unsigned_abs());
            let large = s.ugt_imm(
                shifted,
                u64::from(SIGNIFICANT) + FIXED_FROM.unsigned_abs() - 1,
            );
            s.choose(
                large,
                |s| scientific(s, at, decimal),
                |s| fixed(s, at, decimal),
            )
        },
    )
}

fn floating<S: Stage>(s: &mut S, at: S::Word, bits: S::Word) -> S::Word {
    let bits = s.and_imm(bits, !SIGN);
    let special = s.ugt_imm(bits, f64::MAX.to_bits());
    s.choose(
        special,
        |s| {
            let infinity = s.eq_imm(bits, f64::INFINITY.to_bits());
            s.choose(
                infinity,
                |s| literal(s, at, b"inf"),
                |s| literal(s, at, b"nan"),
            )
        },
        |s| finite(s, at, bits),
    )
}

pub(in crate::staged) fn write<const FLOAT: bool, S: Stage>(
    s: &mut S,
    base: S::Word,
    bits: S::Word,
) {
    let start = s.add_imm(base, HEADER);
    let minus = s.ugt_imm(bits, i64::MAX as u64);
    let at = s.choose(minus, |s| literal(s, start, b"-"), |_| start);
    let end = if FLOAT {
        floating(s, at, bits)
    } else {
        let n = magnitude(s, bits, minus);
        unsigned(s, at, n, 1)
    };
    let length = s.sub(end, start);
    s.store_u64(ACCESS, base, 0, length);
}

#[cold]
pub fn float_text(value: f64) -> String {
    let mut buffer = [0u8; BYTES as usize];
    let mut stage = crate::staged::Concrete::new(std::ptr::null());
    write::<true, _>(&mut stage, buffer.as_mut_ptr() as u64, value.to_bits());
    let (header, text) = buffer.split_first_chunk::<{ HEADER as usize }>().unwrap();
    let len = u64::from_ne_bytes(*header) as usize;
    String::from_utf8(text[..len].to_vec()).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_match_precise_scientific_rounding() {
        let mut seed = 1u64;
        for _ in 0..4096 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let value = f64::from_bits(seed);
            if !value.is_finite() || value == 0.0 {
                continue;
            }
            let rounded = format!("{:.13e}", value);
            let (digits, exponent) = rounded.split_once('e').unwrap();
            let power: i32 = exponent.parse().unwrap();
            let want = if (-4..14).contains(&power) {
                let text = format!("{:.*}", (13 - power) as usize, value);
                let trimmed = if text.contains('.') {
                    text.trim_end_matches('0').trim_end_matches('.')
                } else {
                    &text
                };
                if trimmed.contains('.') {
                    trimmed.to_owned()
                } else {
                    format!("{trimmed}.0")
                }
            } else {
                let digits = digits.trim_end_matches('0').trim_end_matches('.');
                format!("{digits}e{power:+03}")
            };
            assert_eq!(float_text(value), want, "{seed:x}");
        }
    }
}
