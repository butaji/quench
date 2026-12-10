//! Native StringDecoder byte state shared with configured Node algorithms.
use crate::modules::buffer_codec;

pub(crate) struct Layout;
impl Layout {
    pub(crate) const INCOMPLETE_START: usize = 0;
    pub(crate) const INCOMPLETE_END: usize = Self::INCOMPLETE_START + 4;
    pub(crate) const MISSING: usize = Self::INCOMPLETE_END;
    pub(crate) const BUFFERED: usize = Self::MISSING + 1;
    pub(crate) const ENCODING: usize = Self::BUFFERED + 1;
    pub(crate) const SIZE: usize = Self::ENCODING + 1;
}
// Indices are the stable native encoding ABI, also used by internal/util.
pub(crate) const ENCODINGS: &[&str] = &[
    "ascii",
    "utf8",
    "base64",
    "utf16le",
    "latin1",
    "hex",
    "buffer",
    "base64url",
];

pub(crate) const MAX_STRING_BYTES: usize = quench_runtime::NativeContext::MAX_STRING_CODE_UNITS;
#[derive(Debug)]
pub(crate) struct StringTooLong;
fn make_string(bytes: &[u8], encoding: &str) -> Result<Vec<u16>, StringTooLong> {
    if encoding == "utf8" && bytes.len() > MAX_STRING_BYTES {
        return Err(StringTooLong);
    }
    buffer_codec::decode_units_limited(bytes, encoding, MAX_STRING_BYTES).ok_or(StringTooLong)
}

/// Length of the UTF-8 sequence that `lead` starts; zero for a non-lead byte.
fn utf8_sequence_length(lead: u8) -> usize {
    if lead & 0xe0 == 0xc0 {
        2
    } else if lead & 0xf0 == 0xe0 {
        3
    } else if lead & 0xf8 == 0xf0 {
        4
    } else {
        0
    }
}

/// The trailing UTF-8 sequence of `input` that is still incomplete, as
/// (buffered, missing) byte counts.
fn utf8_tail(input: &[u8]) -> (usize, usize) {
    let mut buffered = 0;
    for &byte in input.iter().rev() {
        buffered += 1;
        if byte & 0xc0 != 0x80 {
            let total = utf8_sequence_length(byte);
            if buffered >= total {
                buffered = 0;
            }
            let missing = if buffered == 0 { 0 } else { total - buffered };
            return (buffered, missing);
        }
        if buffered >= Layout::INCOMPLETE_END || buffered == input.len() {
            return (0, 0);
        }
    }
    (0, 0)
}

/// The (buffered, missing) byte counts of the incomplete character `input` ends in.
fn incomplete_tail(encoding: &str, input: &[u8]) -> (usize, usize) {
    if encoding == "utf8" && input[input.len() - 1] & 0x80 != 0 {
        utf8_tail(input)
    } else if encoding == "utf16le" {
        if input.len() % 2 == 1 {
            (1, 1)
        } else if input[input.len() - 1] & 0xfc == 0xd8 {
            (2, 2)
        } else {
            (0, 0)
        }
    } else if matches!(encoding, "base64" | "base64url") {
        let buffered = input.len() % 3;
        (buffered, if buffered > 0 { 3 - buffered } else { 0 })
    } else {
        (0, 0)
    }
}

pub(crate) struct DecoderState(pub(crate) [u8; Layout::SIZE]);
impl DecoderState {
    fn encoding(&self) -> &'static str {
        ENCODINGS[self.0[Layout::ENCODING] as usize]
    }
    fn buffered(&self) -> usize {
        self.0[Layout::BUFFERED] as usize
    }
    fn missing(&self) -> usize {
        self.0[Layout::MISSING] as usize
    }
    pub(crate) fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let state = Self(bytes.try_into().ok()?);
        ((state.0[Layout::ENCODING] as usize) < ENCODINGS.len()
            && ENCODINGS[state.0[Layout::ENCODING] as usize] != "buffer"
            && (state.buffered() == 0) == (state.missing() == 0)
            && state.buffered() + state.missing() <= Layout::INCOMPLETE_END)
            .then_some(state)
    }
    /// Finishes a character split across calls; returns the text it completes.
    fn complete_pending(
        &mut self,
        encoding: &str,
        input: &mut &[u8],
    ) -> Result<Vec<u16>, StringTooLong> {
        if self.missing() == 0 {
            return Ok(Vec::new());
        }
        if encoding == "utf8" {
            self.take_unexpected_continuations(input);
        }
        let found = input.len().min(self.missing());
        let buffered = self.buffered();
        self.0[buffered..buffered + found].copy_from_slice(&input[..found]);
        *input = &input[found..];
        self.0[Layout::MISSING] -= found as u8;
        self.0[Layout::BUFFERED] += found as u8;
        if self.missing() == 0 {
            let text = make_string(&self.0[..self.buffered()], encoding)?;
            self.0[Layout::BUFFERED] = 0;
            return Ok(text);
        }
        Ok(Vec::new())
    }
    /// A UTF-8 continuation byte is expected but another byte comes first: the
    /// bytes before it are part of the pending character.
    fn take_unexpected_continuations(&mut self, input: &mut &[u8]) {
        let unexpected = input
            .iter()
            .take(self.missing())
            .position(|byte| byte & 0xc0 != 0x80);
        if let Some(count) = unexpected {
            let buffered = self.buffered();
            self.0[buffered..buffered + count].copy_from_slice(&input[..count]);
            self.0[Layout::BUFFERED] += count as u8;
            self.0[Layout::MISSING] = 0;
            *input = &input[count..];
        }
    }
    pub(crate) fn decode(&mut self, mut input: &[u8]) -> Result<Vec<u16>, StringTooLong> {
        let encoding = self.encoding();
        if matches!(encoding, "ascii" | "latin1" | "hex") {
            return make_string(input, encoding);
        }
        let mut result = self.complete_pending(encoding, &mut input)?;
        if input.is_empty() {
            return Ok(result);
        }
        debug_assert_eq!(self.missing(), 0);
        debug_assert_eq!(self.buffered(), 0);
        let (buffered, missing) = incomplete_tail(encoding, input);
        self.0[Layout::BUFFERED] = buffered as u8;
        self.0[Layout::MISSING] = missing as u8;
        let complete = input.len() - buffered;
        if buffered > 0 {
            self.0[..buffered].copy_from_slice(&input[complete..]);
        }
        let body = make_string(&input[..complete], encoding)?;
        if result.len() > MAX_STRING_BYTES - body.len() {
            return Err(StringTooLong);
        }
        result.extend(body);
        Ok(result)
    }
    pub(crate) fn flush(&mut self) -> Result<Vec<u16>, StringTooLong> {
        if self.encoding() == "utf16le" && self.buffered() % 2 == 1 {
            self.0[Layout::MISSING] -= 1;
            self.0[Layout::BUFFERED] -= 1;
        }
        if self.buffered() == 0 {
            return Ok(Vec::new());
        }
        let result = make_string(&self.0[..self.buffered()], self.encoding())?;
        self.0[Layout::MISSING] = 0;
        self.0[Layout::BUFFERED] = 0;
        Ok(result)
    }
}
