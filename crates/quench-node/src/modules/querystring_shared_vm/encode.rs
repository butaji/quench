//! UTF-8 percent-encoding of UTF-16 code units, as `querystring.escape` writes it.

/// UTF-8 lead bytes and continuation masks `encodeStr` writes.
const CONTINUATION: u32 = 0x80;
const CONTINUATION_BITS: u32 = 0x3f;
const TWO_BYTE_LEAD: u32 = 0xc0;
const THREE_BYTE_LEAD: u32 = 0xe0;
const FOUR_BYTE_LEAD: u32 = 0xf0;
const ONE_BYTE_LIMIT: u16 = 0x80;
const TWO_BYTE_LIMIT: u16 = 0x800;
const SURROGATE_START: u16 = 0xd800;
const SURROGATE_END: u16 = 0xe000;
const SURROGATE_BITS: u32 = 0x3ff;
const SUPPLEMENTARY_START: u32 = 0x10000;
/// The code point bits that the second, third and fourth bytes of a UTF-8 sequence carry,
/// by how far down they sit.
const UTF8_SHIFT_1: u32 = 6;
const UTF8_SHIFT_2: u32 = 12;
const UTF8_SHIFT_3: u32 = 18;

/// Appends `byte` as a `%XX` escape.
fn push_percent_byte(output: &mut Vec<u16>, byte: u32) {
    output.extend(format!("%{byte:02X}").encode_utf16());
}

/// Appends the four UTF-8 bytes of the surrogate pair `high low`.
fn push_surrogate_pair(output: &mut Vec<u16>, high: u16, low: u16) {
    let low = u32::from(low) & SURROGATE_BITS;
    let point = SUPPLEMENTARY_START
        + (((u32::from(high) & SURROGATE_BITS) << SURROGATE_BITS.count_ones()) | low);
    push_percent_byte(output, FOUR_BYTE_LEAD | (point >> UTF8_SHIFT_3));
    push_percent_byte(
        output,
        CONTINUATION | ((point >> UTF8_SHIFT_2) & CONTINUATION_BITS),
    );
    push_percent_byte(
        output,
        CONTINUATION | ((point >> UTF8_SHIFT_1) & CONTINUATION_BITS),
    );
    push_percent_byte(output, CONTINUATION | (point & CONTINUATION_BITS));
}

/// `encodeStr(str, noEscape, hexTable)`: percent-encodes UTF-8, failing on a lone
/// surrogate at the end of the string.
pub(crate) fn encode_units(units: &[u16], keep: fn(u16) -> bool) -> Option<Vec<u16>> {
    let mut output = Vec::with_capacity(units.len());
    let mut index = 0;
    while index < units.len() {
        let unit = units[index];
        let code = u32::from(unit);
        if unit < ONE_BYTE_LIMIT {
            if keep(unit) {
                output.push(unit);
            } else {
                push_percent_byte(&mut output, code);
            }
        } else if unit < TWO_BYTE_LIMIT {
            push_percent_byte(&mut output, TWO_BYTE_LEAD | (code >> UTF8_SHIFT_1));
            push_percent_byte(&mut output, CONTINUATION | (code & CONTINUATION_BITS));
        } else if !(SURROGATE_START..SURROGATE_END).contains(&unit) {
            push_percent_byte(&mut output, THREE_BYTE_LEAD | (code >> UTF8_SHIFT_2));
            push_percent_byte(
                &mut output,
                CONTINUATION | ((code >> UTF8_SHIFT_1) & CONTINUATION_BITS),
            );
            push_percent_byte(&mut output, CONTINUATION | (code & CONTINUATION_BITS));
        } else {
            index += 1;
            push_surrogate_pair(&mut output, unit, *units.get(index)?);
        }
        index += 1;
    }
    Some(output)
}
