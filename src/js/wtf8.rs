//! Zero-dependency WTF-8 encoding/decoding for JS strings preserving unpaired UTF-16 surrogates.

/// Push a single UTF-16 code unit onto `out` as WTF-8, merging an adjacent high+low surrogate pair
/// into its 4-byte UTF-8 scalar encoding.
pub(super) fn push_code_unit(out: &mut Vec<u8>, u: u16) {
    if (0xDC00..=0xDFFF).contains(&u) && out.len() >= 3 {
        let n = out.len();
        let (b0, b1, b2) = (out[n - 3], out[n - 2], out[n - 1]);
        if b0 == 0xED && (0xA0..=0xAF).contains(&b1) && (0x80..=0xBF).contains(&b2) {
            let hi = (0xD000u32) | (((b1 & 0x3F) as u32) << 6) | ((b2 & 0x3F) as u32);
            let cp = 0x10000 + ((hi - 0xD800) << 10) + ((u - 0xDC00) as u32);
            out.truncate(n - 3);
            push_4byte(out, cp);
            return;
        }
    }
    if u < 0x80 {
        out.push(u as u8);
    } else if u < 0x800 {
        out.push(0xC0 | (u >> 6) as u8);
        out.push(0x80 | (u & 0x3F) as u8);
    } else {
        out.push(0xE0 | (u >> 12) as u8);
        out.push(0x80 | ((u >> 6) & 0x3F) as u8);
        out.push(0x80 | (u & 0x3F) as u8);
    }
}

#[inline]
fn push_4byte(out: &mut Vec<u8>, cp: u32) {
    out.push(0xF0 | (cp >> 18) as u8);
    out.push(0x80 | ((cp >> 12) & 0x3F) as u8);
    out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
    out.push(0x80 | (cp & 0x3F) as u8);
}

/// Push a Unicode code point `0..=0x10FFFF` (including lone surrogates) onto `out` as WTF-8.
pub(super) fn push_code_point(out: &mut Vec<u8>, cp: u32) {
    if cp <= 0xFFFF {
        push_code_unit(out, cp as u16);
    } else {
        push_4byte(out, cp);
    }
}


/// Convert WTF-8 JS source bytes to valid UTF-8 for the host parser. Unpaired surrogate
/// code units cannot be represented in Rust `str`, so map them injectively into a
/// reserved supplementary private-use window absent from the source; lowering restores
/// the exact WTF-8 bytes wherever they reach a JS value or regular expression pattern.
pub(super) fn source_text(bytes: &[u8]) -> (std::borrow::Cow<'_, str>, Option<u32>) {
    if bytes.is_ascii() {
        return (std::borrow::Cow::Borrowed(std::str::from_utf8(bytes).unwrap_or("")), None);
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return (std::borrow::Cow::Borrowed(s), None);
    }
    let surr = |b: &[u8], i: usize| -> Option<u16> {
        if i + 2 < b.len()
            && b[i] == 0xED
            && (0xA0..=0xBF).contains(&b[i + 1])
            && (0x80..=0xBF).contains(&b[i + 2])
        {
            Some((0xD000u16 | (((b[i + 1] & 0x3F) as u16) << 6) | ((b[i + 2] & 0x3F) as u16)) as u16)
        } else {
            None
        }
    };
    let mut base = 0xF0000u32;
    while base <= 0x10F800 {
        let mut hit = false;
        let mut i = 0usize;
        while i < bytes.len() {
            if surr(bytes, i).is_some() {
                i += 3;
                continue;
            }
            let b0 = bytes[i];
            let len = if b0 < 0x80 { 1 } else if b0 & 0xE0 == 0xC0 { 2 }
                else if b0 & 0xF0 == 0xE0 { 3 } else if b0 & 0xF8 == 0xF0 { 4 } else { 1 };
            let end = (i + len).min(bytes.len());
            if let Ok(s) = std::str::from_utf8(&bytes[i..end]) {
                if let Some(c) = s.chars().next() {
                    let cp = c as u32;
                    if cp >= base && cp < base + 0x800 {
                        hit = true;
                        break;
                    }
                }
            }
            i = end;
        }
        if !hit {
            break;
        }
        base += 0x800;
    }
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(u) = surr(bytes, i) {
            if let Some(c) = char::from_u32(base + (u - 0xD800) as u32) {
                out.push(c);
            }
            i += 3;
        } else if let Ok(s) = std::str::from_utf8(&bytes[i..]) {
            out.push_str(s);
            break;
        } else {
            let v = std::str::from_utf8(&bytes[i..]).err().unwrap();
            let valid = v.valid_up_to();
            if valid > 0 {
                out.push_str(std::str::from_utf8(&bytes[i..i + valid]).unwrap());
                i += valid;
            } else {
                out.push('\u{FFFD}');
                i += v.error_len().unwrap_or(1);
            }
        }
    }
    (std::borrow::Cow::Owned(out), Some(base))
}

pub(super) fn has_sentinel(s: &str, base: Option<u32>) -> bool {
    let Some(base) = base else { return false; };
    s.chars().any(|c| {
        let cp = c as u32;
        cp >= base && cp < base + 0x800
    })
}

/// Restore sentinel characters to WTF-8 lone surrogate bytes.
pub(super) fn restore_surrogates(bytes: &[u8], base: Option<u32>) -> Vec<u8> {
    let Some(base) = base else { return bytes.to_vec(); };
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let b0 = bytes[i];
        if b0 < 0x80 {
            out.push(b0);
            i += 1;
            continue;
        }
        let len = if b0 & 0xE0 == 0xC0 { 2 } else if b0 & 0xF0 == 0xE0 { 3 } else if b0 & 0xF8 == 0xF0 { 4 } else { 1 };
        let end = (i + len).min(bytes.len());
        if let Ok(s) = std::str::from_utf8(&bytes[i..end]) {
            if let Some(c) = s.chars().next() {
                let cp = c as u32;
                if cp >= base && cp < base + 0x800 {
                    push_code_point(&mut out, 0xD800 + (cp - base));
                    i = end;
                    continue;
                }
            }
        }
        out.push(b0);
        i += 1;
    }
    out
}

/// Decode WTF-8 bytes into UTF-16 code units, preserving lone surrogates.
pub(super) fn decode_utf16(bytes: &[u8]) -> Vec<u16> {
    if bytes.is_ascii() {
        return bytes.iter().map(|&b| b as u16).collect();
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        if b0 < 0x80 {
            out.push(b0 as u16);
            i += 1;
        } else if b0 & 0xE0 == 0xC0 && i + 1 < bytes.len() && bytes[i + 1] & 0xC0 == 0x80 {
            let u = (((b0 & 0x1F) as u16) << 6) | ((bytes[i + 1] & 0x3F) as u16);
            out.push(u);
            i += 2;
        } else if b0 & 0xF0 == 0xE0
            && i + 2 < bytes.len()
            && bytes[i + 1] & 0xC0 == 0x80
            && bytes[i + 2] & 0xC0 == 0x80
        {
            let u = (((b0 & 0x0F) as u16) << 12)
                | (((bytes[i + 1] & 0x3F) as u16) << 6)
                | ((bytes[i + 2] & 0x3F) as u16);
            out.push(u);
            i += 3;
        } else if b0 & 0xF8 == 0xF0
            && i + 3 < bytes.len()
            && bytes[i + 1] & 0xC0 == 0x80
            && bytes[i + 2] & 0xC0 == 0x80
            && bytes[i + 3] & 0xC0 == 0x80
        {
            let cp = (((b0 & 0x07) as u32) << 18)
                | (((bytes[i + 1] & 0x3F) as u32) << 12)
                | (((bytes[i + 2] & 0x3F) as u32) << 6)
                | ((bytes[i + 3] & 0x3F) as u32);
            if let Some(sub) = cp.checked_sub(0x10000) {
                out.push((0xD800 + (sub >> 10)) as u16);
                out.push((0xDC00 + (sub & 0x3FF)) as u16);
            } else {
                out.push(cp as u16);
            }
            i += 4;
        } else {
            out.push(0xFFFD);
            i += 1;
        }
    }
    out
}

/// Count UTF-16 code units in WTF-8 bytes without allocating.
pub(super) fn count_utf16(bytes: &[u8]) -> usize {
    if bytes.is_ascii() {
        return bytes.len();
    }
    let (mut n, mut i) = (0usize, 0usize);
    while i < bytes.len() {
        let b0 = bytes[i];
        if b0 < 0x80 {
            n += 1;
            i += 1;
        } else if b0 & 0xE0 == 0xC0 && i + 1 < bytes.len() && bytes[i + 1] & 0xC0 == 0x80 {
            n += 1;
            i += 2;
        } else if b0 & 0xF0 == 0xE0
            && i + 2 < bytes.len()
            && bytes[i + 1] & 0xC0 == 0x80
            && bytes[i + 2] & 0xC0 == 0x80
        {
            n += 1;
            i += 3;
        } else if b0 & 0xF8 == 0xF0
            && i + 3 < bytes.len()
            && bytes[i + 1] & 0xC0 == 0x80
            && bytes[i + 2] & 0xC0 == 0x80
            && bytes[i + 3] & 0xC0 == 0x80
        {
            n += 2;
            i += 4;
        } else {
            n += 1;
            i += 1;
        }
    }
    n
}

/// Encode UTF-16 code units into WTF-8 bytes.
pub(super) fn encode_utf16(units: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(units.len());
    for &u in units {
        push_code_unit(&mut out, u);
    }
    out
}

fn hex_val(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u32),
        b'a'..=b'f' => Some((b - b'a' + 10) as u32),
        b'A'..=b'F' => Some((b - b'A' + 10) as u32),
        _ => None,
    }
}

fn parse_fixed_hex(s: &[u8], i: &mut usize, n: usize) -> Option<u32> {
    let mut v = 0u32;
    for k in 0..n {
        v = (v << 4) | hex_val(*s.get(*i + k)?)?;
    }
    *i += n;
    Some(v)
}

/// Unescape a JS raw string literal (stripping outer quotes when `strip_quotes`) or template raw
/// segment into WTF-8 bytes, preserving unpaired `\uD800`..`\uDFFF` escapes.
pub(super) fn unescape_js_str(raw: &str, strip_quotes: bool) -> Vec<u8> {
    let src = if strip_quotes && raw.len() >= 2 { &raw[1..raw.len() - 1] } else { raw };
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' || i + 1 >= b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        i += 1;
        match b[i] {
            b'n' => { out.push(b'\n'); i += 1; }
            b'r' => { out.push(b'\r'); i += 1; }
            b't' => { out.push(b'\t'); i += 1; }
            b'b' => { out.push(0x08); i += 1; }
            b'f' => { out.push(0x0C); i += 1; }
            b'v' => { out.push(0x0B); i += 1; }
            b'\\' | b'\'' | b'"' => { out.push(b[i]); i += 1; }
            b'\n' => { i += 1; }
            b'\r' => { i += if b.get(i + 1) == Some(&b'\n') { 2 } else { 1 }; }
            b'x' => {
                i += 1;
                if let Some(cp) = parse_fixed_hex(b, &mut i, 2) {
                    push_code_point(&mut out, cp);
                } else {
                    out.push(b'x');
                }
            }
            b'u' => {
                i += 1;
                if b.get(i) == Some(&b'{') {
                    let mut j = i + 1;
                    let mut cp = 0u32;
                    while j < b.len() && b[j] != b'}' {
                        if let Some(d) = hex_val(b[j]) {
                            cp = (cp << 4) | d;
                        }
                        j += 1;
                    }
                    if b.get(j) == Some(&b'}') {
                        push_code_point(&mut out, cp);
                        i = j + 1;
                    } else {
                        out.push(b'u');
                    }
                } else if let Some(cp) = parse_fixed_hex(b, &mut i, 4) {
                    push_code_unit(&mut out, cp as u16);
                } else {
                    out.push(b'u');
                }
            }
            b'0'..=b'7' => {
                let mut val = (b[i] - b'0') as u16;
                i += 1;
                if !strip_quotes && val == 0 {
                    out.push(0);
                    continue;
                }
                if i < b.len() && (b'0'..=b'7').contains(&b[i]) {
                    val = val * 8 + (b[i] - b'0') as u16;
                    i += 1;
                    if val < 32 && i < b.len() && (b'0'..=b'7').contains(&b[i]) {
                        val = val * 8 + (b[i] - b'0') as u16;
                        i += 1;
                    }
                }
                push_code_unit(&mut out, val);
            }
            _ => {
                let ch_start = i;
                let ch = src[ch_start..].chars().next();
                if let Some(c) = ch {
                    if c != '\u{2028}' && c != '\u{2029}' {
                        out.extend_from_slice(&b[ch_start..ch_start + c.len_utf8()]);
                    }
                    i += c.len_utf8();
                } else {
                    out.push(b[i]);
                    i += 1;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lone_surrogates_roundtrip() {
        let enc = encode_utf16(&[0xD800, b'a' as u16, 0xDFFF]);
        assert_eq!(count_utf16(&enc), 3);
        assert_eq!(decode_utf16(&enc), vec![0xD800, b'a' as u16, 0xDFFF]);
    }

    #[test]
    fn surrogate_pair_merges_to_utf8() {
        let enc = encode_utf16(&[0xD83D, 0xDC38]);
        assert_eq!(enc, "🐸".as_bytes());
        assert_eq!(count_utf16(&enc), 2);
        assert_eq!(decode_utf16(&enc), vec![0xD83D, 0xDC38]);
    }

    #[test]
    fn unescape_preserves_lone_surrogates() {
        let enc = unescape_js_str("\"\\uD800a\\uDFFF\"", true);
        assert_eq!(decode_utf16(&enc), vec![0xD800, b'a' as u16, 0xDFFF]);
    }

    #[test]
    fn unescape_merges_surrogate_pair() {
        let enc = unescape_js_str("\"\\uD83D\\uDC38\"", true);
        assert_eq!(enc, "🐸".as_bytes());
    }
}
