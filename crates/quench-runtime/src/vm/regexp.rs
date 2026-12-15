use quench_rows::SlotIndex;

use super::wtf16::FlatUnits;
use super::*;
use crate::code_dependencies::IntactFuse;
use crate::staged::string_replace::{self, Piece};
use crate::vm::cache_dependents::{ClearOnRetire, HeldCache, hold_fuse};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use quench_edge::ShapeId;

mod ascii;
mod escape;
use escape::escape_regexp_string;
mod steady;
mod steady_ascii;
mod steady_strings;
mod subject_cache;
pub(super) use subject_cache::SubjectCache;
mod literal;
mod literal_matches;
mod replacement;
use replacement::{ReplaceResult, has_substitution, result_length};
mod legacy;
pub(super) use legacy::LegacyRegExpSnapshot;
use legacy::{LegacyRegExpMatch, LegacyStatics};

/// A subject prepared for one operation's searches (`Vm::regexp_subject`).
pub(super) enum PreparedSubject {
    /// Built for this operation alone, as its searches keep nothing in it.
    Local(quench_regexp::Subject),
    /// Shared through the subject cache, which keeps its decoded units.
    Shared(Rc<quench_regexp::Subject>),
}

impl std::ops::Deref for PreparedSubject {
    type Target = quench_regexp::Subject;

    fn deref(&self) -> &quench_regexp::Subject {
        match self {
            Self::Local(subject) => subject,
            Self::Shared(subject) => subject,
        }
    }
}
// A short string's units fit a subject's inline text.
const _: () = assert!(super::wtf16::SHORT_ASCII_CAPACITY <= quench_regexp::INLINE_SUBJECT_BYTES);

use crate::unicode::HIGH_SURROGATE_END;
use crate::unicode::HIGH_SURROGATE_START;
use crate::unicode::LOW_SURROGATE_END;
use crate::unicode::LOW_SURROGATE_START;

mod builtin_layout;
mod construction;
mod exec_results;
mod indices;
mod install;
mod last_index_access;
mod matcher_cache;
mod native_methods;
mod prepared_subject;
mod result_template;
mod snapshot;
mod source_text;
mod substitution;
mod symbol_match;
mod symbol_replace;
mod symbol_split;
pub(super) use matcher_cache::RegExpMatcherCache;
use source_text::{escape_regexp_source, regexp_parser_source};
const REGEXP_ESCAPE: u16 = b'\\' as u16;
const REGEXP_DELIMITER: u16 = b'/' as u16;
const REGEXP_NEWLINE: u16 = b'\n' as u16;
const REGEXP_CARRIAGE_RETURN: u16 = b'\r' as u16;
const REGEXP_LINE_SEPARATOR: u16 = 0x2028;
const REGEXP_PARAGRAPH_SEPARATOR: u16 = 0x2029;
const REGEXP_LEGACY_CAPTURE_COUNT: usize = 9;
const REPLACEMENT_CAPTURE_RADIX: usize = 10;
const REGEXP_SEARCH_NOT_FOUND_INDEX: f64 = -1.0;
const REGEXP_LEGACY_ACCESSOR_GROUPS: &[(&[&str], bool)] = &[
    (&["input", "$_"], true),
    (&["lastMatch", "$&"], false),
    (&["lastParen", "$+"], false),
    (&["leftContext", "$`"], false),
    (&["rightContext", "$'"], false),
];

#[quench_macros::test_visible]
pub(super) struct RegExpIntrinsics {
    pub(super) constructor: Value,
    pub(super) prototype: Value,
    legacy: LegacyStatics,
    /// The own-property layout every builtin exec result shares, recorded from the first.
    pub(super) result_template: Option<RegExpResultTemplate>,
    /// Where `regexp_builtin_exec_matcher` last proved the builtin exec (`RegExpExecProof`);
    /// a memo, never snapshotted.
    pub(super) exec_proof: ExecProofs,
    /// A function value found to be this realm's builtin `exec`: a function's kind never
    /// changes, so the prototype's `exec` slot holding this value needs no further look.
    /// Rooted (`gc.rs`), so the handle names it for as long as the memo does.
    pub(super) builtin_exec: std::cell::Cell<Option<Value>>,
}

/// Where RegExps of one shape, whose prototype is the realm's `%RegExp.prototype%`, find
/// their `exec` while the proof's entry stands: no own `exec`, and the prototype's in a data slot.
/// The entry holds the layout of the prototype (`Vm::watched_hold_chain`) and the RegExpExec fuse,
/// so a change to the layout, or a break of the fuse, empties it; a layout change of another
/// prototype leaves it standing. The slot's value may change in place, so each use reads it.
/// The exec proofs of the RegExp shapes a realm's searches met (`RegExpExecProof`), one per
/// shape: literals cloned from a site and RegExps made by the constructor can differ in shape,
/// and one slot made a loop alternating them prove its exec again at every call.
pub(super) struct ExecProofs {
    entries: std::cell::RefCell<[Option<RegExpExecProof>; EXEC_PROOFS]>,
    next: std::cell::Cell<u8>,
}

const EXEC_PROOFS: usize = 4;

/// A clone is an empty memo: the proofs are re-made on demand, so none is duplicated.
impl Clone for ExecProofs {
    fn clone(&self) -> Self {
        Self::empty()
    }
}

impl ExecProofs {
    pub(super) fn empty() -> Self {
        Self {
            entries: std::cell::RefCell::new([const { None }; EXEC_PROOFS]),
            next: std::cell::Cell::new(0),
        }
    }

    /// Only the receiver's proof needs to consult its dependency.
    #[inline(always)]
    pub(super) fn find(&self, shape: ShapeId) -> Option<SlotIndex> {
        self.entries.borrow().iter().flatten()
            .find(|proof| proof.shape == shape)?
            .slot.with(|slot| *slot)
    }

    /// Publish only after both subscriptions succeed. A failure leaves the previous cache intact.
    fn record(
        &self,
        shape: ShapeId,
        slot: SlotIndex,
        subscribe: impl FnOnce(&Rc<ClearOnRetire>) -> bool,
    ) -> bool {
        let Some(slot) = HeldCache::hold(slot, |dep| {
            subscribe(dep) && hold_fuse(dep, IntactFuse::RegExpExec)
        }) else {
            return false;
        };
        let mut entries = self.entries.borrow_mut();
        let at = entries.iter().position(|entry| entry.as_ref().is_some_and(|old| old.shape == shape))
            .or_else(|| entries.iter().position(|entry| entry.as_ref().is_none_or(|old| !old.slot.is_held())))
            .unwrap_or_else(|| {
                let at = usize::from(self.next.get());
                self.next.set(((at + 1) % EXEC_PROOFS) as u8);
                at
            });
        entries[at] = Some(RegExpExecProof { shape, slot });
        true
    }
}

struct RegExpExecProof {
    shape: ShapeId,
    slot: HeldCache<SlotIndex>,
}

#[cfg(test)]
mod exec_proof_tests {
    use super::*;
    use crate::code_dependencies::{DependentCode, retire_fuse};

    #[test]
    fn only_the_current_chain_and_fuse_can_retire_a_proof() {
        let proofs = ExecProofs::empty();
        let shape = ShapeId::from_raw(1);
        let first = SlotIndex::from_word(2);
        let second = SlotIndex::from_word(3);
        let mut chain = None;
        assert!(proofs.record(shape, first, |dep| {
            chain = Some(dep.clone());
            true
        }));
        assert!(!proofs.record(shape, second, |_| false));
        assert_eq!(proofs.find(shape), Some(first));
        assert_eq!(proofs.clone().find(shape), None);
        assert!(proofs.record(shape, second, |_| true));
        chain.unwrap().retire();
        assert_eq!(proofs.find(shape), Some(second));
        retire_fuse(IntactFuse::RegExpExec);
        assert_eq!(proofs.find(shape), None);
    }

    #[test]
    fn reuse_retired_slots_before_evicting_live_shapes() {
        let proofs = ExecProofs::empty();
        let slot = SlotIndex::from_word(5);
        let mut chain = None;
        for i in 0..EXEC_PROOFS as u32 {
            assert!(proofs.record(ShapeId::from_raw(i), slot, |dep| {
                chain = Some(dep.clone());
                true
            }));
        }
        chain.unwrap().retire();
        assert_eq!(proofs.find(ShapeId::from_raw(EXEC_PROOFS as u32 - 1)), None);
        for i in 0..2 {
            assert!(proofs.record(ShapeId::from_raw(EXEC_PROOFS as u32 + i), slot, |_| true));
            assert_eq!(proofs.find(ShapeId::from_raw(0)), (i == 0).then_some(slot));
        }
    }
}

/// An exec result's `index`, `input` and `groups` layout. `anchor` is an object of that
/// shape that keeps it alive; the slots locate each property in it.
#[derive(Clone, Copy)]
pub(super) struct RegExpResultTemplate {
    pub(super) anchor: Value,
    slots: RegExpResultSlots,
}

/// Where an exec result's `index`, `input` and `groups` sit in its recorded layout.
#[derive(Clone, Copy)]
struct RegExpResultSlots {
    index: SlotIndex,
    input: SlotIndex,
    groups: SlotIndex,
}

impl RegExpResultSlots {
    /// The property values in storage order.
    fn values(
        self,
        index: Value,
        input: Value,
        groups: Value,
    ) -> [Value; REGEXP_RESULT_PROPERTY_COUNT] {
        let mut values = [Value::UNDEFINED; REGEXP_RESULT_PROPERTY_COUNT];
        values[self.index.index()] = index;
        values[self.input.index()] = input;
        values[self.groups.index()] = groups;
        values
    }
}
/// `index`, `input` and `groups`.
const REGEXP_RESULT_PROPERTY_COUNT: usize = 3;

impl RegExpIntrinsics {
    #[quench_macros::test_visible]
    pub(super) fn new(constructor: Value, prototype: Value) -> Self {
        Self {
            constructor,
            prototype,
            legacy: LegacyStatics::EMPTY,
            result_template: None,
            exec_proof: ExecProofs::empty(),
            builtin_exec: std::cell::Cell::new(None),
        }
    }
}

enum RegExpConstructorInput {
    Internal {
        source: JsString,
        original_flags: Option<String>,
    },
    Observable {
        source: Value,
        flags: Value,
    },
}

/// The realm, prototype and shapes proving a RegExp method lookup. A value change
/// in place preserves this layout, so readers still check the slot or hold its value.
#[derive(Clone, Copy)]
pub(super) struct RegExpLayout<M = ()> {
    realm: Value,
    prototype_object: Value,
    receiver: ShapeId,
    prototype: ShapeId,
    slot: SlotIndex,
    method: M,
}

impl<M> RegExpLayout<M> {
    #[inline]
    fn matches(&self, realm: Value, proto: Value, receiver: ShapeId) -> bool {
        self.realm == realm && self.prototype_object == proto && self.receiver == receiver
    }
}

/// A symbol method can additionally hold both the method and exec values.
pub(super) struct SymbolMethod {
    symbol: Value,
    steady: Option<HeldCache<()>>,
}

/// The receiver shapes a program's RegExps commonly share, each proven once: a literal's,
/// a `new RegExp` result's (its `Constructed` transition), and a subclass instance's.
pub(super) const REGEXP_RECEIVER_SHAPES: usize = 4;

/// Records `entry` in a shape-proof cache of at most `capacity` entries, evicting the oldest.
fn remember_shape_proof<T>(cache: &mut Vec<T>, capacity: usize, entry: T) {
    if cache.len() == capacity {
        cache.remove(0);
    }
    cache.push(entry);
}

/// The symbol methods a string method looks up on a RegExp argument: `@@replace`,
/// `@@split`, `@@match`, `@@matchAll` and `@@search`, each proven per receiver shape.
pub(super) const REGEXP_SYMBOL_LAYOUTS: usize = 5;

/// The replace value of a fast `RegExp.prototype[@@replace]`: a template already converted
/// to a string, or a callable invoked per match.
#[derive(Clone, Copy)]
enum FastReplacement<'a> {
    Template(&'a JsString),
    Function(Value),
}

impl Vm {
    /// `ToString(Get(R, "flags"))`. Where the builtin layout holds
    /// (`regexp_builtin_layout_proof`), the `flags` getter and each flag getter it calls only
    /// read the RegExp's own flags, so the result is those flags in the getter's order, the
    /// order of `REGEXP_FLAG_ACCESSORS`.
    fn regexp_flags_text(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<JsString, JsError> {
        if matches!(self.heap.get(receiver), Some(Cell::RegExp { .. }))
            && self.regexp_builtin_layout_proof(receiver).is_some()
            && let Some(Cell::RegExp { meta, .. }) = self.heap.get(receiver)
        {
            return Ok(JsString::from_text(&meta.flags.to_source_string()));
        }
        let atom = self.atom.runtime.regexp_flags;
        let value = self.get_property(p, receiver, atom)?;
        self.coerce_js_string(p, value)
    }
}

pub(super) fn advance_string_index_units(
    input: super::wtf16::Units<'_>,
    index: usize,
    unicode: bool,
) -> usize {
    if unicode
        && input.get(index).is_some_and(|unit| {
            (HIGH_SURROGATE_START..=HIGH_SURROGATE_END).contains(&unit)
                && input
                    .get(index + 1)
                    .is_some_and(|next| (LOW_SURROGATE_START..=LOW_SURROGATE_END).contains(&next))
        })
    {
        index + super::wtf16::UNITS_PER_PAIR
    } else {
        index + 1
    }
}

pub(super) fn regexp_named_capture_ranges(
    matched: &quench_regexp::Match,
) -> Vec<(String, Option<Range<usize>>)> {
    let mut groups: Vec<(String, Option<Range<usize>>)> = Vec::new();
    for (name, range) in matched.named_groups() {
        if let Some((_, existing)) = groups.iter_mut().find(|(known, _)| known == name) {
            if existing.is_none() {
                *existing = range;
            }
        } else {
            groups.push((name.to_owned(), range));
        }
    }
    groups
}

pub use quench_regexp::RegExpFlags;

/// The flags of a pattern whose text compilation validated (`RegExpFlags::parse`).
pub(crate) fn validated_flags(text: &str) -> RegExpFlags {
    RegExpFlags::parse(text).expect("compiled RegExp flags are valid")
}

pub(super) const REGEXP_FLAG_ACCESSORS: &[(&str, Native, RegExpFlags)] = &[
    ("hasIndices", Native::RegExpHasIndices, RegExpFlags::HAS_INDICES),
    ("global", Native::RegExpGlobal, RegExpFlags::GLOBAL),
    ("ignoreCase", Native::RegExpIgnoreCase, RegExpFlags::IGNORE_CASE),
    ("multiline", Native::RegExpMultiline, RegExpFlags::MULTILINE),
    ("dotAll", Native::RegExpDotAll, RegExpFlags::DOT_ALL),
    ("unicode", Native::RegExpUnicode, RegExpFlags::UNICODE),
    ("unicodeSets", Native::RegExpUnicodeSets, RegExpFlags::UNICODE_SETS),
    ("sticky", Native::RegExpSticky, RegExpFlags::STICKY),
];

/// What is known of a pattern's validity when its matcher is compiled. A literal's pattern
/// passed its program's early errors (`compile::early::regexp_early_error`), and a snapshot's
/// was compiled once already, so neither is validated again; any other pattern is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PatternValidity {
    EarlyChecked,
    Unchecked,
}
