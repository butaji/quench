//! `btoa` and `atob` of `internalBinding('buffer')`: base64 between latin1 strings and bytes,
//! with the WHATWG forgiving-base64 rules for decoding.
use super::*;
use crate::modules::buffer_codec as codec;

/// `btoa`'s result for input outside latin1.
const BTOA_INVALID_CHARACTER: f64 = -1.0;
/// `atob` failure results (lib/buffer.js `atob`).
const ATOB_REMAINDER: f64 = -1.0;
const ATOB_INVALID_CHARACTER: f64 = -2.0;
/// Each complete forgiving-base64 quantum is four characters.
const BASE64_QUANTUM: usize = 4;
const BASE64_PADDING: u8 = b'=';
/// The most trailing padding characters forgiving-base64 removes.
const BASE64_MAX_PADDING: usize = 2;

/// `btoa(string)`: base64 of a latin1 string, or -1 outside latin1.
pub(crate) fn btoa(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let string = arg(c, args, 0);
    let units = string_units(c, string)?;
    let bytes: Option<Vec<u8>> = units.iter().map(|unit| u8::try_from(*unit).ok()).collect();
    Ok(match bytes {
        Some(bytes) => c.string_rooted(&codec::base64_encode(&bytes, true, false)),
        None => c.number(BTOA_INVALID_CHARACTER),
    })
}

/// WHATWG forgiving-base64 decode: the bytes, or Node's `atob` failure result.
pub(crate) fn forgiving_base64(units: &[u16]) -> Result<Vec<u8>, f64> {
    const ASCII_WHITESPACE: [u16; 5] = [0x09, 0x0a, 0x0c, 0x0d, 0x20];
    let mut data: Vec<u8> = Vec::with_capacity(units.len());
    for unit in units.iter().filter(|unit| !ASCII_WHITESPACE.contains(unit)) {
        data.push(u8::try_from(*unit).map_err(|_| ATOB_INVALID_CHARACTER)?);
    }
    if data.len().is_multiple_of(BASE64_QUANTUM) {
        for _ in 0..BASE64_MAX_PADDING {
            if data.last() == Some(&BASE64_PADDING) {
                data.pop();
            }
        }
    }
    if !data
        .iter()
        .all(|byte| codec::is_standard_base64_digit(*byte))
    {
        return Err(ATOB_INVALID_CHARACTER);
    }
    if data.len() % BASE64_QUANTUM == 1 {
        return Err(ATOB_REMAINDER);
    }
    Ok(codec::base64_decode(&data))
}

/// `atob(string)`: the decoded latin1 string, or a negative failure result.
pub(crate) fn atob(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let string = arg(c, args, 0);
    let units = string_units(c, string)?;
    Ok(match forgiving_base64(&units) {
        Ok(bytes) => {
            let units: Vec<u16> = bytes.into_iter().map(u16::from).collect();
            c.string_units_rooted(&units)
        }
        Err(code) => c.number(code),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgiving_base64_reports_node_failures() {
        let units = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        assert_eq!(forgiving_base64(&units("YQ==")), Ok(b"a".to_vec()));
        assert_eq!(forgiving_base64(&units(" Y Q ")), Ok(b"a".to_vec()));
        assert_eq!(forgiving_base64(&units("a")), Err(ATOB_REMAINDER));
        assert_eq!(forgiving_base64(&units("a*")), Err(ATOB_INVALID_CHARACTER));
    }
}
