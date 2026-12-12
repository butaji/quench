//! WHATWG label resolution and stateless decoding shared by Node adapters.

pub(crate) fn decode_bytes(encoding: &str, bytes: &[u8], fatal: bool) -> Result<String, ()> {
    #[cfg(quench_icu)]
    if needs_icu(encoding) {
        // Node follows the Encoding Standard's GBK decoder alias while keeping
        // the public canonical label as gbk.
        let converter = if encoding == "gbk" {
            "gb18030"
        } else {
            encoding
        };
        return super::text_decoder_icu::decode(converter, bytes, fatal);
    }
    let codec = encoding_rs::Encoding::for_label_no_replacement(encoding.as_bytes()).ok_or(())?;
    // TextDecoder handles its matching BOM through ignoreBOM. Codec sniffing
    // would incorrectly switch an explicitly requested UTF-8/UTF-16 encoding.
    if fatal {
        codec
            .decode_without_bom_handling_and_without_replacement(bytes)
            .map(|text| text.into_owned())
            .ok_or(())
    } else {
        Ok(codec.decode_without_bom_handling(bytes).0.into_owned())
    }
}

pub(crate) fn canonical_encoding(label: &str) -> Option<String> {
    encoding_rs::Encoding::for_label(label.as_bytes())
        .map(|encoding| encoding.name().to_ascii_lowercase())
        .filter(|encoding| cfg!(quench_icu) || !needs_icu(encoding))
}

fn needs_icu(encoding: &str) -> bool {
    encoding_rs::Encoding::for_label(encoding.as_bytes()).is_some_and(|codec| {
        !codec.is_single_byte()
            && !matches!(encoding, "utf-8" | "utf-16le" | "utf-16be" | "replacement")
    })
}

/// Lead bytes of the Encoding Standard's UTF-8 decoder. C0 and C1 are never leads: they
/// would only encode overlong two-byte forms.
const UTF8_LEAD_2_FIRST: u8 = 0xC2;
const UTF8_LEAD_2_LAST: u8 = 0xDF;
/// E0 and ED narrow the second byte to exclude overlong forms and surrogates.
const UTF8_LEAD_E0: u8 = 0xE0;
const UTF8_LEAD_ED: u8 = 0xED;
const UTF8_LEAD_3_FIRST: u8 = 0xE1;
const UTF8_LEAD_3_LAST: u8 = 0xEC;
const UTF8_LEAD_3_TOP_FIRST: u8 = 0xEE;
const UTF8_LEAD_3_TOP_LAST: u8 = 0xEF;
/// F0 and F4 narrow the second byte to the code points U+10000..=U+10FFFF.
const UTF8_LEAD_F0: u8 = 0xF0;
const UTF8_LEAD_F4: u8 = 0xF4;
const UTF8_LEAD_4_FIRST: u8 = 0xF1;
const UTF8_LEAD_4_LAST: u8 = 0xF3;
/// The second-byte bounds those narrowed leads impose.
const UTF8_SECOND_AFTER_E0: u8 = 0xA0;
const UTF8_SECOND_BEFORE_SURROGATES: u8 = 0x9F;
const UTF8_SECOND_AFTER_F0: u8 = 0x90;
const UTF8_SECOND_BEFORE_F4: u8 = 0x8F;

/// The UTF-8 sequence bounds of the Encoding Standard's decoder: the byte range a lead
/// byte's second byte must fall in, and how many continuation bytes the lead needs.
fn utf8_lead(lead: u8) -> Option<(std::ops::RangeInclusive<u8>, usize)> {
    match lead {
        UTF8_LEAD_2_FIRST..=UTF8_LEAD_2_LAST => Some((UTF8_CONTINUATION, 1)),
        UTF8_LEAD_E0 => Some((
            UTF8_SECOND_AFTER_E0..=UTF8_CONTINUATION_MAX,
            UTF8_CONTINUATIONS_3,
        )),
        UTF8_LEAD_ED => Some((
            UTF8_CONTINUATION_MIN..=UTF8_SECOND_BEFORE_SURROGATES,
            UTF8_CONTINUATIONS_3,
        )),
        UTF8_LEAD_3_FIRST..=UTF8_LEAD_3_LAST | UTF8_LEAD_3_TOP_FIRST..=UTF8_LEAD_3_TOP_LAST => {
            Some((UTF8_CONTINUATION, UTF8_CONTINUATIONS_3))
        }
        UTF8_LEAD_F0 => Some((
            UTF8_SECOND_AFTER_F0..=UTF8_CONTINUATION_MAX,
            UTF8_CONTINUATIONS_4,
        )),
        UTF8_LEAD_F4 => Some((
            UTF8_CONTINUATION_MIN..=UTF8_SECOND_BEFORE_F4,
            UTF8_CONTINUATIONS_4,
        )),
        UTF8_LEAD_4_FIRST..=UTF8_LEAD_4_LAST => Some((UTF8_CONTINUATION, UTF8_CONTINUATIONS_4)),
        _ => None,
    }
}

/// The longest UTF-8 sequence a lead byte starts, and the continuation byte range.
const UTF8_MAX_SEQUENCE: usize = 4;
/// A sequence of n bytes has n - 1 continuation bytes after its lead.
const UTF8_CONTINUATIONS_4: usize = UTF8_MAX_SEQUENCE - 1;
const UTF8_CONTINUATIONS_3: usize = UTF8_CONTINUATIONS_4 - 1;
const UTF8_CONTINUATION_MIN: u8 = 0x80;
const UTF8_CONTINUATION_MAX: u8 = 0xBF;
const UTF8_CONTINUATION: std::ops::RangeInclusive<u8> =
    UTF8_CONTINUATION_MIN..=UTF8_CONTINUATION_MAX;
/// UTF-16's code unit width, and the high (lead) surrogate range.
const UTF16_UNIT: usize = 2;
const HIGH_SURROGATES: std::ops::RangeInclusive<u16> = 0xD800..=0xDBFF;

/// How many trailing bytes of `bytes` begin a character a later chunk may complete: a
/// streaming decode keeps them for the next call. Encodings without multi-byte sequences
/// keep none.
pub(crate) fn incomplete_tail(encoding: &str, bytes: &[u8]) -> usize {
    match encoding {
        "utf-8" => utf8_incomplete_tail(bytes),
        "utf-16le" | "utf-16be" => utf16_incomplete_tail(encoding, bytes),
        _ => 0,
    }
}

/// The UTF-8 tail: the last lead byte within reach whose sequence is still short and whose
/// bytes so far are valid.
fn utf8_incomplete_tail(bytes: &[u8]) -> usize {
    let start = bytes.len().saturating_sub(UTF8_MAX_SEQUENCE - 1);
    for lead_index in (start..bytes.len()).rev() {
        let Some((second, continuation)) = utf8_lead(bytes[lead_index]) else {
            continue;
        };
        let tail = &bytes[lead_index + 1..];
        let valid = tail.iter().enumerate().all(|(index, byte)| {
            if index == 0 {
                second.contains(byte)
            } else {
                UTF8_CONTINUATION.contains(byte)
            }
        });
        return if valid && tail.len() < continuation {
            bytes.len() - lead_index
        } else {
            0
        };
    }
    0
}

/// The UTF-16 tail: an odd trailing byte, and a final high surrogate awaiting its low half.
fn utf16_incomplete_tail(encoding: &str, bytes: &[u8]) -> usize {
    let odd = bytes.len() % UTF16_UNIT;
    let whole = bytes.len() - odd;
    if whole < UTF16_UNIT {
        return odd;
    }
    let unit = [bytes[whole - UTF16_UNIT], bytes[whole - 1]];
    let unit = if encoding == "utf-16le" {
        u16::from_le_bytes(unit)
    } else {
        u16::from_be_bytes(unit)
    };
    if HIGH_SURROGATES.contains(&unit) {
        odd + UTF16_UNIT
    } else {
        odd
    }
}
