//! Source text of a program: retained bodies, rope and kept text, and record hooks.

#[allow(unused_imports)]
use super::*;

/// The source text a program retains for diagnostics and `Function.prototype.toString`: its
/// own copy, static host text (an embedded library) the compiled source wrapped, or the text
/// its compile-cache entry keeps after its encoding (`binary::append_kept_source`), read in
/// place from the host's mapping.
#[quench_macros::test_visible]
#[derive(Clone, Debug)]
pub(crate) enum SourceText {
    Shared(std::sync::Arc<str>),
    /// The text of a guest string the program compiled from (an eval's source), shared with
    /// that string's storage.
    Local(std::rc::Rc<str>),
    /// The text of a host caller's owned string, which the program keeps as it is: a host that
    /// already owns its source hands the string over instead of a copy of it.
    Owned(std::rc::Rc<String>),
    Static(&'static str),
    Kept(KeptText),
    /// The text of an eval's guest string that was a rope of ASCII text: the program keeps the
    /// rope, whose pieces other strings share, and makes the text flat only when read, never
    /// inside the string (`RopeText`).
    Rope(RopeText),
}

/// A rope's text, made flat on first read into a buffer of its own. Inspector code-load
/// evaluates `function testN() { ${payload} }` per iteration: each program kept its own
/// 2 MB flat copy for the function `testN` it defines, never read again, where the rope's
/// pieces share the payload.
#[derive(Clone)]
pub(crate) struct RopeText {
    pub(super) string: crate::vm::wtf16::JsString,
    pub(super) flat: std::rc::Rc<std::cell::OnceCell<std::rc::Rc<str>>>,
}

impl RopeText {
    /// The text's length in bytes, which for ASCII is its units, read without making it flat.
    #[inline]
    pub(crate) fn len_units(&self) -> usize {
        self.string.len()
    }

    /// `string`'s text kept as its rope, when it is an unflattened rope of ASCII text.
    #[inline]
    pub(crate) fn of(string: &crate::vm::wtf16::JsString) -> Option<Self> {
        string.is_unflattened_ascii_rope().then(|| Self {
            string: string.clone(),
            flat: Default::default(),
        })
    }
}

impl std::ops::Deref for RopeText {
    type Target = str;
    #[inline(always)]
    fn deref(&self) -> &str {
        self.flat.get_or_init(|| {
            let units = self.string.flat_unkept();
            std::rc::Rc::from(
                units
                    .ascii_str()
                    .expect("an ASCII rope flattens to ASCII text"),
            )
        })
    }
}

impl std::fmt::Debug for RopeText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RopeText")
            .field("len", &self.string.len())
            .field("flat", &self.flat.get().is_some())
            .finish()
    }
}

/// Text inside kept bytes: valid UTF-8, checked when made (`KeptText::new`).
#[derive(Clone)]
pub(crate) struct KeptText {
    pub(super) bytes: KeptBytes,
    pub(super) range: std::ops::Range<usize>,
}

impl KeptText {
    /// The text `range` of `bytes` holds, if it is UTF-8.
    #[inline]
    pub(crate) fn new(bytes: KeptBytes, range: std::ops::Range<usize>) -> Option<Self> {
        std::str::from_utf8((*bytes).as_ref().get(range.clone())?).ok()?;
        Some(Self { bytes, range })
    }
}

impl std::ops::Deref for KeptText {
    type Target = str;
    #[inline(always)]
    fn deref(&self) -> &str {
        // SAFETY: `new` checked that the range holds UTF-8, and kept bytes never change.
        unsafe { std::str::from_utf8_unchecked(&(*self.bytes).as_ref()[self.range.clone()]) }
    }
}

impl std::fmt::Debug for KeptText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("KeptText")
            .field("len", &self.range.len())
            .finish()
    }
}

/// The first `len` bytes of kept bytes: a compile-cache entry's encoding, without the source
/// text after it.
pub(super) struct KeptPrefix {
    pub(super) bytes: KeptBytes,
    pub(super) len: usize,
}

impl AsRef<[u8]> for KeptPrefix {
    fn as_ref(&self) -> &[u8] {
        &(*self.bytes).as_ref()[..self.len]
    }
}

/// What the host does with a deferred record's bytes once they are decoded, set once by the
/// embedding: the decoded function lives on the heap, so the bytes are read again only if the
/// record is released and decoded anew, and a mapped compile-cache entry need not keep them
/// resident (Air: 94 of a 123-page entry resident at its peak, its records decoded).
pub(super) static RECORD_READ: std::sync::OnceLock<fn(&[u8])> = std::sync::OnceLock::new();

/// Sets `RECORD_READ`; the first call wins.
#[inline]
pub fn set_record_read(action: fn(&[u8])) {
    let _ = RECORD_READ.set(action);
}

/// What the host does each time a function's record is built on its first use (lowered, decoded
/// or compiled again), set once by the embedding: new code joining a run is the work its
/// code-page policy follows (a work clock that runs without collections).
pub(super) static RECORD_BUILT: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// Sets `RECORD_BUILT`; the first call wins.
#[inline]
pub fn set_record_built(action: fn()) {
    let _ = RECORD_BUILT.set(action);
}

/// A compile-cache entry split into its encoding and the source text
/// `binary::append_kept_source` kept after it, when it keeps `source_len` bytes of text whose
/// checksum holds; the entry itself otherwise.
pub(crate) fn split_kept_source(
    entry: KeptBytes,
    source_len: usize,
) -> Result<(KeptBytes, SourceText), KeptBytes> {
    let Some(range) =
        binary::kept_source_range((*entry).as_ref()).filter(|range| range.len() == source_len)
    else {
        return Err(entry);
    };
    let Some(text) = KeptText::new(entry.clone(), range.clone()) else {
        return Err(entry);
    };
    let encoding: KeptBytes = std::rc::Rc::new(KeptPrefix {
        bytes: entry,
        len: range.start,
    });
    Ok((encoding, SourceText::Kept(text)))
}
impl SourceText {
    /// The text's length in bytes, read without making a rope flat.
    #[allow(clippy::len_without_is_empty)]
    #[inline]
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Rope(rope) => rope.len_units(),
            text => str::len(text),
        }
    }
}

impl std::ops::Deref for SourceText {
    type Target = str;
    #[inline(always)]
    fn deref(&self) -> &str {
        match self {
            Self::Shared(text) => text,
            Self::Local(text) => text,
            Self::Owned(text) => text,
            Self::Static(text) => text,
            Self::Kept(text) => text,
            Self::Rope(text) => text,
        }
    }
}
