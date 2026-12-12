//! RFC 3492 decoding: the basic prefix and the generalized variable-length delta stream.
use super::{
    BASE, BASIC_LIMIT, DELIMITER, Failure, INITIAL_BIAS, INITIAL_N, MAX_INT, adapt, basic_to_digit,
    threshold,
};

/// The basic code points before the last delimiter, which `decode` copies through.
fn decode_basic_units(input: &[u16], basic: usize) -> Result<Vec<u32>, Failure> {
    let mut output = Vec::with_capacity(input.len());
    for &unit in &input[..basic] {
        if u32::from(unit) >= BASIC_LIMIT {
            return Err(Failure::NotBasic);
        }
        output.push(u32::from(unit));
    }
    Ok(output)
}

/// Reads one generalized variable-length integer of the delta stream, adding it to `i`.
fn read_delta(input: &[u16], index: &mut usize, mut i: u32, bias: u32) -> Result<u32, Failure> {
    let mut w = 1u32;
    let mut k = BASE;
    loop {
        let unit = *input.get(*index).ok_or(Failure::InvalidInput)?;
        *index += 1;
        let digit = basic_to_digit(unit);
        if digit >= BASE {
            return Err(Failure::InvalidInput);
        }
        if digit > (MAX_INT - i) / w {
            return Err(Failure::Overflow);
        }
        i += digit * w;
        let t = threshold(k, bias);
        if digit < t {
            return Ok(i);
        }
        if w > MAX_INT / (BASE - t) {
            return Err(Failure::Overflow);
        }
        w *= BASE - t;
        k += BASE;
    }
}

/// `punycode.decode`: the code points a Punycode string encodes.
pub(super) fn decode_points(input: &[u16]) -> Result<Vec<u32>, Failure> {
    let basic = input
        .iter()
        .rposition(|unit| *unit == DELIMITER)
        .unwrap_or(0);
    let mut output = decode_basic_units(input, basic)?;
    let (mut i, mut n, mut bias) = (0u32, INITIAL_N, INITIAL_BIAS);
    let mut index = if basic > 0 { basic + 1 } else { 0 };
    while index < input.len() {
        let old = i;
        i = read_delta(input, &mut index, i, bias)?;
        let out = output.len() as u32 + 1;
        bias = adapt(i - old, out, old == 0);
        if i / out > MAX_INT - n {
            return Err(Failure::Overflow);
        }
        n += i / out;
        i %= out;
        output.insert(i as usize, n);
        i += 1;
    }
    Ok(output)
}
