//! ICU converters with Node's streaming, error and BOM lifecycle.
//! Converter ownership stays in Rust; each successful open is closed exactly once.
use std::{
    ffi::{CString, c_char, c_void},
    ptr,
};
type Callback = unsafe extern "C" fn(*const c_void, *mut c_void, *const c_char, i32, i32, *mut i32);
const UCNV_UTF8: i32 = 4;
const UCNV_UTF16_BIG_ENDIAN: i32 = 5;
const UCNV_UTF16_LITTLE_ENDIAN: i32 = 6;
const MAX_UTF16_UNITS_PER_SCALAR: usize = 2;
/// The UTF-16 byte-order mark that Node drops from the start of a stream.
const BYTE_ORDER_MARK: u16 = 0xfeff;
extern "C" {
    #[link_name = concat!("ucnv_open_", env!("QUENCH_ICU_MAJOR"))]
    fn open(name: *const c_char, status: *mut i32) -> *mut c_void;
    #[link_name = concat!("ucnv_close_", env!("QUENCH_ICU_MAJOR"))]
    fn close(converter: *mut c_void);
    #[link_name = concat!("ucnv_getType_", env!("QUENCH_ICU_MAJOR"))]
    fn kind(converter: *const c_void) -> i32;
    #[link_name = concat!("ucnv_getMinCharSize_", env!("QUENCH_ICU_MAJOR"))]
    fn min_char_size(converter: *const c_void) -> i8;
    #[link_name = concat!("ucnv_setSubstChars_", env!("QUENCH_ICU_MAJOR"))]
    fn substitute(converter: *mut c_void, bytes: *const c_char, length: i8, status: *mut i32);
    #[link_name = concat!("ucnv_setToUCallBack_", env!("QUENCH_ICU_MAJOR"))]
    fn callback(
        converter: *mut c_void,
        action: Option<Callback>,
        context: *const c_void,
        old: *mut Option<Callback>,
        old_context: *mut *const c_void,
        status: *mut i32,
    );
    #[link_name = concat!("UCNV_TO_U_CALLBACK_STOP_", env!("QUENCH_ICU_MAJOR"))]
    fn stop(
        context: *const c_void,
        args: *mut c_void,
        source: *const c_char,
        length: i32,
        reason: i32,
        status: *mut i32,
    );
    #[link_name = concat!("ucnv_toUCountPending_", env!("QUENCH_ICU_MAJOR"))]
    fn pending(converter: *const c_void, status: *mut i32) -> i32;
    #[link_name = concat!("ucnv_reset_", env!("QUENCH_ICU_MAJOR"))]
    fn reset(converter: *mut c_void);
    #[link_name = concat!("ucnv_toUnicode_", env!("QUENCH_ICU_MAJOR"))]
    fn to_unicode(
        converter: *mut c_void,
        target: *mut *mut u16,
        target_limit: *const u16,
        source: *mut *const c_char,
        source_limit: *const c_char,
        offsets: *mut i32,
        flush: i8,
        status: *mut i32,
    );
}
/// One successful ICU open has one Rust owner, including setup failures.
struct Handle(ptr::NonNull<c_void>);
impl Handle {
    fn open(name: &str) -> Result<Self, i32> {
        let name = CString::new(name).map_err(|_| ILLEGAL_ARGUMENT)?;
        let mut status = 0;
        // SAFETY: the name is NUL-terminated and the status output is live.
        let raw = unsafe { open(name.as_ptr(), &mut status) };
        let handle = Self(ptr::NonNull::new(raw).ok_or(status.max(ILLEGAL_ARGUMENT))?);
        if status > 0 {
            return Err(status);
        }
        Ok(handle)
    }
    fn as_ptr(&self) -> *mut c_void {
        self.0.as_ptr()
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle exclusively owns one successful ucnv_open result.
        unsafe { close(self.as_ptr()) }
    }
}
pub(crate) struct Converter {
    raw: Handle,
    minimum: usize,
    unicode: bool,
    ignore_bom: bool,
    bom_seen: bool,
}
impl Converter {
    pub(crate) fn new(name: &str, fatal: bool, ignore_bom: bool) -> Result<Self, ()> {
        let raw = Handle::open(name).map_err(|_| ())?;
        if fatal {
            set_stop_callback(&raw)?;
        }
        let minimum = substitution_width(&raw)?;
        // SAFETY: converter type is an ICU enum returned for this live handle.
        let unicode = matches!(
            unsafe { kind(raw.as_ptr()) },
            UCNV_UTF8 | UCNV_UTF16_BIG_ENDIAN | UCNV_UTF16_LITTLE_ENDIAN
        );
        Ok(Self {
            raw,
            minimum,
            unicode,
            ignore_bom,
            bom_seen: false,
        })
    }
    pub(crate) fn decode(&mut self, bytes: &[u8], flush: bool) -> Result<Vec<u16>, ()> {
        let result = self.decode_chunk(bytes, flush);
        // Node resets a flushed converter even when decoding fails. Streaming
        // failures retain converter/BOM state until a later explicit flush.
        if flush {
            self.bom_seen = false;
            // SAFETY: this converter exclusively owns the live ICU handle.
            unsafe { reset(self.raw.as_ptr()) };
        }
        result
    }

    /// Units ICU still holds from earlier input; only a flush asks for them.
    fn pending_units(&self, flush: bool) -> Result<usize, ()> {
        if !flush {
            return Ok(0);
        }
        let mut status = 0;
        let pending =
            usize::try_from(unsafe { pending(self.raw.as_ptr(), &mut status) }).map_err(|_| ())?;
        if status > 0 {
            return Err(());
        }
        Ok(pending)
    }

    /// One `ucnv_toUnicode` pass into a buffer of `limit` units.
    fn convert_units(&self, bytes: &[u8], flush: bool, limit: usize) -> Result<Vec<u16>, ()> {
        let mut output = vec![0_u16; limit];
        let mut empty = [0_u16; 1];
        let begin = if limit == 0 {
            empty.as_mut_ptr()
        } else {
            output.as_mut_ptr()
        };
        let mut target = begin;
        let mut source = bytes.as_ptr().cast();
        let mut status = 0;
        unsafe {
            to_unicode(
                self.raw.as_ptr(),
                &mut target,
                begin.add(limit),
                &mut source,
                bytes.as_ptr().add(bytes.len()).cast(),
                ptr::null_mut(),
                i8::from(flush),
                &mut status,
            )
        };
        if status > 0 {
            return Err(());
        }
        let written = unsafe { target.offset_from(begin) };
        if written < 0 || written as usize > limit {
            return Err(());
        }
        output.truncate(written as usize);
        Ok(output)
    }

    /// Node drops a leading byte-order mark once per stream, for Unicode encodings.
    fn strip_bom(&mut self, output: &mut Vec<u16>) {
        if !output.is_empty() && self.unicode && !self.ignore_bom && !self.bom_seen {
            self.bom_seen = true;
            if output[0] == BYTE_ORDER_MARK {
                output.remove(0);
            }
        }
    }

    fn decode_chunk(&mut self, bytes: &[u8], flush: bool) -> Result<Vec<u16>, ()> {
        let pending = self.pending_units(flush)?;
        let limit = MAX_UTF16_UNITS_PER_SCALAR
            .checked_mul(self.minimum)
            .and_then(|n| n.checked_mul(bytes.len().max(pending)))
            .ok_or(())?;
        let mut output = self.convert_units(bytes, flush, limit)?;
        self.strip_bom(&mut output);
        Ok(output)
    }
}

/// Makes ICU's STOP callback the converter's error policy, for fatal decoding.
fn set_stop_callback(raw: &Handle) -> Result<(), ()> {
    let mut status = 0;
    // SAFETY: the converter is live; the ICU STOP callback has the
    // declared ABI and needs no context or previous callback outputs.
    unsafe {
        callback(
            raw.as_ptr(),
            Some(stop),
            ptr::null(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut status,
        )
    };
    if status > 0 {
        return Err(());
    }
    Ok(())
}

/// The substitution width of the converter: its minimum character size, filled
/// with the substitution character.
fn substitution_width(raw: &Handle) -> Result<usize, ()> {
    // SAFETY: the uniquely owned converter is live for both queries.
    let minimum = unsafe { min_char_size(raw.as_ptr()) };
    if minimum <= 0 {
        return Err(());
    }
    let bytes = vec![b'?'; minimum as usize];
    let mut status = 0;
    // SAFETY: the substitution buffer covers ICU's checked minimum width.
    unsafe { substitute(raw.as_ptr(), bytes.as_ptr().cast(), minimum, &mut status) };
    if status > 0 {
        return Err(());
    }
    Ok(minimum as usize)
}

/// A complete conversion uses the same converter configuration as streaming.
/// BOM handling belongs to the caller for this legacy complete-input entry.
pub(crate) fn decode(encoding: &str, bytes: &[u8], fatal: bool) -> Result<String, ()> {
    let units = Converter::new(encoding, fatal, true)?.decode(bytes, true)?;
    String::from_utf16(&units).map_err(|_| ())
}

// Unicode property values from ICU's public uchar.h, shared with Node's
// GetColumnWidth policy in src/node_i18n.cc.
const EAST_ASIAN_WIDTH: i32 = 0x1004;
const EMOJI_PRESENTATION: i32 = 58;
const EMOJI_MODIFIER: i32 = 59;
const SOFT_HYPHEN: u32 = 0x00ad;
const ZERO_WIDTH_JOINER: u32 = 0x200d;
const NONSPACING_MARK: i8 = 6;
const ENCLOSING_MARK: i8 = 7;
const CONTROL: i8 = 15;
const FORMAT: i8 = 16;
const AMBIGUOUS: i32 = 1;
const FULLWIDTH: i32 = 3;
const WIDE: i32 = 5;
/// Columns that a wide or fullwidth code point occupies.
const WIDE_CHARACTER_COLUMNS: u32 = 2;
extern "C" {
    #[link_name = concat!("u_getIntPropertyValue_", env!("QUENCH_ICU_MAJOR"))]
    fn property(codepoint: i32, property: i32) -> i32;
    #[link_name = concat!("u_hasBinaryProperty_", env!("QUENCH_ICU_MAJOR"))]
    fn binary_property(codepoint: i32, property: i32) -> i8;
    #[link_name = concat!("u_charType_", env!("QUENCH_ICU_MAJOR"))]
    fn category(codepoint: i32) -> i8;
}

/// The properties of one code point that determine its terminal width.
struct CodepointProps {
    east_asian: i32,
    emoji: bool,
    modifier: bool,
    category: i8,
}

fn codepoint_props(codepoint: u32) -> CodepointProps {
    // SAFETY: the public ICU property APIs accept every Unicode code point,
    // including surrogate values, and all property selectors are uchar.h enums.
    unsafe {
        CodepointProps {
            east_asian: property(codepoint as i32, EAST_ASIAN_WIDTH),
            emoji: binary_property(codepoint as i32, EMOJI_PRESENTATION) != 0,
            modifier: binary_property(codepoint as i32, EMOJI_MODIFIER) != 0,
            category: category(codepoint as i32),
        }
    }
}

/// Columns that one code point occupies.
fn column_width(props: &CodepointProps, codepoint: u32, ambiguous: bool) -> u32 {
    match props.east_asian {
        FULLWIDTH | WIDE => WIDE_CHARACTER_COLUMNS,
        AMBIGUOUS if ambiguous => WIDE_CHARACTER_COLUMNS,
        0 | AMBIGUOUS if props.emoji => WIDE_CHARACTER_COLUMNS,
        _ if codepoint != SOFT_HYPHEN
            && (matches!(
                props.category,
                NONSPACING_MARK | ENCLOSING_MARK | CONTROL | FORMAT
            ) || props.modifier) =>
        {
            0
        }
        _ => 1,
    }
}

pub(crate) fn string_width(units: &[u16], ambiguous: bool, expand_emoji: bool) -> u32 {
    let mut previous = 0;
    let mut width = 0;
    // Lone surrogates remain code points, as in ICU's U16_NEXT macro.
    for decoded in char::decode_utf16(units.iter().copied()) {
        let codepoint = decoded.map_or_else(|e| u32::from(e.unpaired_surrogate()), u32::from);
        let props = codepoint_props(codepoint);
        if expand_emoji || previous != ZERO_WIDTH_JOINER || !(props.emoji || props.modifier) {
            width += column_width(&props, codepoint, ambiguous);
        }
        previous = codepoint;
    }
    width
}

const ILLEGAL_ARGUMENT: i32 = 1; // U_ILLEGAL_ARGUMENT_ERROR, utypes.h.
const INVALID_CHARACTER: i32 = 10; // U_INVALID_CHAR_FOUND, utypes.h.
extern "C" {
    #[link_name = concat!("ucnv_getMaxCharSize_", env!("QUENCH_ICU_MAJOR"))]
    fn max_char_size(converter: *const c_void) -> i8;
    #[link_name = concat!("ucnv_convertEx_", env!("QUENCH_ICU_MAJOR"))]
    fn convert_ex(
        to: *mut c_void,
        from: *mut c_void,
        target: *mut *mut c_char,
        target_limit: *const c_char,
        source: *mut *const c_char,
        source_limit: *const c_char,
        pivot_start: *mut u16,
        pivot_source: *mut *mut u16,
        pivot_target: *mut *mut u16,
        pivot_limit: *const u16,
        reset: i8,
        flush: i8,
        status: *mut i32,
    );
    #[link_name = concat!("ucnv_fromUChars_", env!("QUENCH_ICU_MAJOR"))]
    fn from_units(
        converter: *mut c_void,
        target: *mut c_char,
        capacity: i32,
        source: *const u16,
        length: i32,
        status: *mut i32,
    ) -> i32;
    #[link_name = concat!("u_errorName_", env!("QUENCH_ICU_MAJOR"))]
    fn error_name(status: i32) -> *const c_char;
}

pub(crate) fn status_name(status: i32) -> String {
    // SAFETY: ICU returns a static NUL-terminated name for every status value.
    unsafe { std::ffi::CStr::from_ptr(error_name(status)) }
        .to_string_lossy()
        .into_owned()
}

/// The UTF-16LE code units of a byte buffer; a trailing odd byte is dropped.
fn utf16le_units(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<{ std::mem::size_of::<u16>() }>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect()
}

fn utf8_to_utf16le(bytes: &[u8]) -> Result<Vec<u8>, i32> {
    let text = std::str::from_utf8(bytes).map_err(|_| INVALID_CHARACTER)?;
    if text.is_empty() {
        return Err(INVALID_CHARACTER);
    }
    Ok(text.encode_utf16().flat_map(u16::to_le_bytes).collect())
}

fn utf16le_to_utf8(bytes: &[u8]) -> Result<Vec<u8>, i32> {
    let text = String::from_utf16(&utf16le_units(bytes)).map_err(|_| INVALID_CHARACTER)?;
    if text.is_empty() {
        return Err(INVALID_CHARACTER);
    }
    Ok(text.into_bytes())
}

/// Encodes UTF-16LE code units through ICU's `ucnv_fromUChars`.
fn utf16le_to_converter(to: &Converter, bytes: &[u8]) -> Result<Vec<u8>, i32> {
    let units = utf16le_units(bytes);
    let length = i32::try_from(units.len()).map_err(|_| ILLEGAL_ARGUMENT)?;
    let mut output = vec![0_u8; units.len()];
    let mut status = 0;
    // SAFETY: all buffers cover the checked lengths; the uniquely owned
    // destination converter remains live for the complete conversion.
    let written = unsafe {
        from_units(
            to.raw.as_ptr(),
            output.as_mut_ptr().cast(),
            length,
            units.as_ptr(),
            length,
            &mut status,
        )
    };
    if status > 0 {
        return Err(status);
    }
    output.truncate(written as usize);
    Ok(output)
}

/// Converts through ICU's `ucnv_convertEx`, with the source opened by name.
fn convert_through_icu(to: &Converter, from_name: &str, bytes: &[u8]) -> Result<Vec<u8>, i32> {
    // Node leaves the source converter at ICU's default substitution policy.
    let source_converter = Handle::open(from_name)?;
    // SAFETY: the target converter is live; ICU's maximum width is positive.
    let maximum = unsafe { max_char_size(to.raw.as_ptr()) };
    let capacity = bytes
        .len()
        .checked_mul(maximum as usize)
        .ok_or(ILLEGAL_ARGUMENT)?;
    let mut output = vec![0_u8; capacity.max(1)];
    let written = convert_into(to, &source_converter, bytes, &mut output, capacity)?;
    output.truncate(written);
    Ok(output)
}

/// Runs one ICU `convert_ex` into `output`, whose first `capacity` bytes are the target bound.
/// Returns the number of bytes written.
fn convert_into(
    to: &Converter,
    source_converter: &Handle,
    bytes: &[u8],
    output: &mut [u8],
    capacity: usize,
) -> Result<usize, i32> {
    let begin = output.as_mut_ptr().cast::<c_char>();
    let mut target = begin;
    let mut source = bytes.as_ptr().cast();
    let mut status = 0;
    // SAFETY: both converters are uniquely owned, all bounds refer to live
    // allocations, and null pivot pointers request ICU's internal pivot buffer.
    unsafe {
        convert_ex(
            to.raw.as_ptr(),
            source_converter.as_ptr(),
            &mut target,
            begin.add(capacity),
            &mut source,
            bytes.as_ptr().add(bytes.len()).cast(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
            1,
            1,
            &mut status,
        );
    }
    if status > 0 {
        return Err(status);
    }
    // SAFETY: successful ICU conversion leaves target within this allocation.
    Ok(unsafe { target.offset_from(begin) } as usize)
}

/// Conversions Node performs without ICU; `None` when ICU is needed.
fn native_transcode(bytes: &[u8], from: &str, to: &str) -> Option<Result<Vec<u8>, i32>> {
    match (from, to) {
        // Node's SIMD Latin-1 path preserves all eight bits even for ASCII input.
        ("ascii" | "latin1", "utf16le") => Some(Ok(bytes.iter().flat_map(|b| [*b, 0]).collect())),
        ("utf8", "utf16le") => Some(utf8_to_utf16le(bytes)),
        ("utf16le", "utf8") => Some(utf16le_to_utf8(bytes)),
        _ => None,
    }
}

/// The ICU converter name of a Node encoding.
fn icu_name(encoding: &str) -> Option<&'static str> {
    match encoding {
        "ascii" => Some("us-ascii"),
        "latin1" => Some("iso8859-1"),
        "utf8" => Some("utf-8"),
        "utf16le" => Some("utf16le"),
        _ => None,
    }
}

pub(crate) fn transcode(bytes: &[u8], from: &str, to: &str) -> Result<Vec<u8>, i32> {
    let from_name = icu_name(from).ok_or(ILLEGAL_ARGUMENT)?;
    let to_name = icu_name(to).ok_or(ILLEGAL_ARGUMENT)?;
    if let Some(result) = native_transcode(bytes, from, to) {
        return result;
    }
    let target_converter = Converter::new(to_name, false, true).map_err(|_| ILLEGAL_ARGUMENT)?;
    if from == "utf16le" && to != "utf16le" {
        return utf16le_to_converter(&target_converter, bytes);
    }
    convert_through_icu(&target_converter, from_name, bytes)
}
