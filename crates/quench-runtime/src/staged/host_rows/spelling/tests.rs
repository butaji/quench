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
