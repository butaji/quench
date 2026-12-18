//! Source text of a program: retained bodies, rope and kept text, and record hooks.

use quench_stack::lazy::{Block, Lazy};
use std::convert::Infallible;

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
    /// Indirect eval/rope-leaf text whose heap box drops as soon as strong references hit 0.
    LocalLeaf(std::rc::Rc<Box<str>>),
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
    pub(super) flat: std::rc::Rc<Lazy<FlatRope>>,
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn deref(&self) -> &str {
        let flat = self.flat.get(&self.string);
        flat
    }
}

/// A rope's flat ASCII text, made by its first read (`RopeText`).
pub(super) struct FlatRope;

impl Block for FlatRope {
    type Source = ();
    type Ready = std::rc::Rc<str>;
    type Ctx<'c> = &'c crate::vm::wtf16::JsString;
    type Error = Infallible;

    fn materialize((): &(), string: &crate::vm::wtf16::JsString) -> Result<Self::Ready, Infallible> {
        let units = string.flat_unkept();
        Ok(std::rc::Rc::from(
            units
                .ascii_str()
                .expect("an ASCII rope flattens to ASCII text"),
        ))
    }
}

impl std::fmt::Debug for RopeText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RopeText")
            .field("len", &self.string.len())
            .field("flat", &self.flat.peek().is_some())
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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

/// What the host does each time a function's record is built on its first use (lowered, decoded
/// or compiled again), set once by the embedding: new code joining a run is the work its
/// code-page policy follows (a work clock that runs without collections).
pub(super) static RECORD_BUILT: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn deref(&self) -> &str {
        match self {
            Self::Shared(text) => text,
            Self::Local(text) => text,
            Self::LocalLeaf(text) => text,
            Self::Owned(text) => text,
            Self::Static(text) => text,
            Self::Kept(text) => text,
            Self::Rope(text) => text,
        }
    }
}
