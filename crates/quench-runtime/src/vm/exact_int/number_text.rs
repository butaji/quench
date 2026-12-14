//! A float's text in the exact-number languages (Lua's `tostring` and `..`): C's `%.14g`, then `.0`
//! where that text reads as an integer, so a float never prints as an integer.

/// Significant digits of `%.14g`.
const SIGNIFICANT: i32 = 14;
/// The smallest decimal exponent `%g` writes in fixed notation.
const FIXED_FROM: i32 = -4;
/// The digits an exponent is written with at least (`e+05`).
const EXPONENT_DIGITS: usize = 2;

/// `value` as Lua writes a float.
pub fn float_text(value: f64) -> String {
    if value.is_nan() {
        return if value.is_sign_negative() { "-nan" } else { "nan" }.to_owned();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() { "-inf" } else { "inf" }.to_owned();
    }
    let mut text = general(value);
    if text.bytes().all(|byte| byte == b'-' || byte.is_ascii_digit()) {
        text.push_str(".0");
    }
    text
}

/// C's `%.14g` of a finite `value`.
fn general(value: f64) -> String {
    let scientific = format!("{:.*e}", (SIGNIFICANT - 1) as usize, value);
    let (mantissa, exponent) = scientific.split_once('e').expect("`{:e}` writes an exponent");
    let exponent: i32 = exponent.parse().expect("`{:e}` writes a decimal exponent");
    if exponent < FIXED_FROM || exponent >= SIGNIFICANT {
        let sign = if exponent < 0 { '-' } else { '+' };
        let digits = exponent.unsigned_abs();
        return format!("{}e{sign}{digits:0EXPONENT_DIGITS$}", trimmed(mantissa));
    }
    let decimals = (SIGNIFICANT - 1 - exponent) as usize;
    trimmed(&format!("{value:.decimals$}")).to_owned()
}

/// `text` without the trailing zeros of its fraction, and without its point where none remain.
fn trimmed(text: &str) -> &str {
    if !text.contains('.') {
        return text;
    }
    text.trim_end_matches('0').trim_end_matches('.')
}

#[cfg(test)]
mod tests {
    use super::float_text;

    #[test]
    fn floats_print_as_lua_prints_them() {
        let cases = [
            (1.0, "1.0"),
            (-0.0, "-0.0"),
            (0.1, "0.1"),
            (2f64.powi(53), "9.007199254741e+15"),
            (1e100, "1e+100"),
            (1e-5, "1e-05"),
            (123456.789, "123456.789"),
            (1e14, "1e+14"),
            (1e13, "10000000000000.0"),
            (3.14159265358979, "3.1415926535898"),
            (f64::INFINITY, "inf"),
        ];
        for (value, text) in cases {
            assert_eq!(float_text(value), text, "{value}");
        }
    }
}
