//! Payloads of cells that box their fields: dates, regular expressions and symbols.

use super::*;
use quench_stack::lazy::Lazy;
use crate::staged::string_layout::{KIND_LATIN1, NO_RUN, StringText};

/// A PlainDateTime's ISO year, month and day with its hour-through-nanosecond fields, boxed
/// together so the cell keeps four words.
#[derive(Clone, Copy, Debug)]
pub struct IsoDateTimeFields {
    pub date: (i32, u32, u32),
    pub time: [u32; 6],
}

/// A ZonedDateTime's exact time and time-zone identifier, boxed together so the cell keeps
/// four words.
#[derive(Clone, Debug)]
pub struct ZonedInstant {
    pub epoch_nanoseconds: i128,
    pub time_zone: String,
}

/// A RegExp's source text, flags, legacy-constructor owner and compiled matcher: all fixed
/// at creation and replaced together by `RegExp.prototype.compile`.
#[quench_macros::test_visible]
#[derive(Clone)]
pub(crate) struct RegExpMeta {
    pub(crate) source: JsString,
    pub(crate) flags: crate::vm::RegExpFlags,
    // One constructor identity owns creation realm and legacy eligibility.
    pub(crate) legacy_constructor: RegExpLegacyOwner,
    pub(crate) matcher: RegExpMatcher,
}

/// A RegExp's compiled matcher, or none yet: a RegExp restored from a snapshot compiles its
/// pattern on first use (`Vm::regexp_matcher`). A snapshot holds every pattern its builtins
/// create, which a run seldom executes; compiling them all was 5% of restoring the preloaded
/// startup snapshot (x86_64, 2026-10-22).
#[derive(Clone, Default)]
pub(crate) struct RegExpMatcher(pub(crate) Lazy<CompiledMatcher>);

/// A RegExp's matcher, compiled from its record's source and flags on first use (`Vm::regexp_matcher`).
pub(crate) struct CompiledMatcher;

impl RegExpMatcher {
    #[inline]
    pub(crate) fn compiled(matcher: Rc<quench_regexp::Regex>) -> Self {
        Self(Lazy::ready(matcher))
    }
}

impl std::fmt::Debug for RegExpMeta {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RegExpMeta")
            .field("source", &self.source)
            .field("flags", &self.flags)
            .field("legacy_constructor", &self.legacy_constructor)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum RegExpLegacyOwner {
    Enabled(Value),
    Disabled(Value),
}

impl RegExpLegacyOwner {
    #[inline]
    pub(crate) fn constructor(self) -> Value {
        match self {
            Self::Enabled(owner) | Self::Disabled(owner) => owner,
        }
    }
}

/// Native host-private keys remain symbol primitives, but do not participate in
/// ordinary property reflection, inheritance, or proxy interception.
///
/// The description is text in the string arenas (`StringArenas::store`), so the record holds no
/// address and is `Relocatable`: a startup image keeps it verbatim. Its run is released when the
/// symbol is swept (`Heap::sweep_side_records`).
#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct SymbolData {
    /// The description's flat text; the run is `NO_RUN` when there is no description text.
    pub(crate) description: StringText,
    /// 1 when the symbol has a description (an empty one too), 0 for none.
    pub(crate) has_description: u8,
    /// 1 for a host-private symbol, 0 for a public one (`SymbolKind`).
    pub(crate) host_private: u8,
    /// Zeroed: explicit, so the struct has no implicit padding bytes.
    pub(crate) pad: [u8; SYMBOL_PAD_BYTES],
}

// SAFETY: a symbol is its description's `StringText` (integers only) and two flag bytes, with
// zeroed padding: no address in any field, and every bit pattern is a valid record.
unsafe impl crate::heap::side_arena::Relocatable for SymbolData {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SymbolKind {
    Public,
    HostPrivate,
}

/// Bytes of zeroed padding after a symbol's flags.
const SYMBOL_PAD_BYTES: usize = 2;

impl SymbolData {
    /// The record of a symbol whose description text is `description`, already stored.
    #[inline]
    pub(crate) const fn new(description: Option<StringText>, kind: SymbolKind) -> Self {
        let (text, has_description) = match description {
            Some(text) => (text, 1),
            None => (StringText::flat(KIND_LATIN1, 0, NO_RUN), 0),
        };
        Self {
            description: text,
            has_description,
            host_private: matches!(kind, SymbolKind::HostPrivate) as u8,
            pad: [0; SYMBOL_PAD_BYTES],
        }
    }

    /// Whether the symbol is public or host-private.
    #[inline]
    pub(crate) const fn kind(&self) -> SymbolKind {
        if self.host_private == 0 { SymbolKind::Public } else { SymbolKind::HostPrivate }
    }

    /// Whether the symbol has a description, empty or not.
    #[inline]
    pub(crate) const fn has_description(&self) -> bool {
        self.has_description != 0
    }

    /// The units of the description text a symbol charges as external bytes.
    #[inline]
    pub(crate) const fn description_units(&self) -> usize {
        if self.has_description() { self.description.len as usize } else { 0 }
    }
}
