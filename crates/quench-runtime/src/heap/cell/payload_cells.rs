//! Payloads of cells that box their fields: dates, regular expressions and symbols.

use super::*;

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
pub(crate) struct RegExpMatcher(pub(crate) std::cell::OnceCell<Rc<quench_regexp::Regex>>);

impl RegExpMatcher {
    #[inline]
    pub(crate) fn compiled(matcher: Rc<quench_regexp::Regex>) -> Self {
        Self(std::cell::OnceCell::from(matcher))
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
#[quench_macros::test_visible]
#[derive(Clone, Debug)]
pub struct SymbolData {
    // Descriptions are immutable; a slice avoids String capacity metadata so
    // the private-kind tag fits without growing every arena cell.
    pub(crate) description: Option<Box<str>>,
    pub(crate) kind: SymbolKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SymbolKind {
    Public,
    HostPrivate,
}

impl SymbolData {
    #[inline]
    pub fn public(description: Option<String>) -> Self {
        Self {
            description: description.map(String::into_boxed_str),
            kind: SymbolKind::Public,
        }
    }
    #[inline]
    pub(crate) fn host_private(description: Option<String>) -> Self {
        Self {
            description: description.map(String::into_boxed_str),
            kind: SymbolKind::HostPrivate,
        }
    }
}

impl std::ops::Deref for SymbolData {
    type Target = Option<Box<str>>;
    fn deref(&self) -> &Self::Target {
        &self.description
    }
}
