use super::wtf16::FlatUnits;
use super::*;
use crate::staged::string_replace::{self, Piece};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};

mod ascii;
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
use matcher_cache::LAZY_MATCHERS;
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
#[derive(Clone)]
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
/// their `exec` while `cell` holds: no own `exec`, and the prototype's in a data slot. The
/// prototype was marked when the proof was made and the cell is its own (`Vm::chain_cell`),
/// so a change to its layout retires the proof, and another prototype's leaves it; shape
/// compaction retires every cell, so a proof never names a renumbered shape. The slot's value
/// may change in place, so each use reads it.
/// The exec proofs of the RegExp shapes a realm's searches met (`RegExpExecProof`), one per
/// shape: literals cloned from a site and RegExps made by the constructor can differ in shape,
/// and one slot made a loop alternating them prove its exec again at every call.
#[derive(Clone)]
pub(super) struct ExecProofs {
    entries: [std::cell::Cell<Option<RegExpExecProof>>; EXEC_PROOFS],
    next: std::cell::Cell<u8>,
}

const EXEC_PROOFS: usize = 4;

impl ExecProofs {
    pub(super) fn empty() -> Self {
        Self {
            entries: [const { std::cell::Cell::new(None) }; EXEC_PROOFS],
            next: std::cell::Cell::new(0),
        }
    }

    /// The proof for RegExps of `shape` whose cell still holds.
    #[inline(always)]
    pub(super) fn find(&self, shape: u32) -> Option<RegExpExecProof> {
        self.entries.iter().find_map(|entry| {
            entry
                .get()
                .filter(|proof| proof.shape == shape && proof.cell.holds())
        })
    }

    /// Records `proof` over the entry of its shape, else one whose cell retired, else the
    /// oldest.
    pub(super) fn record(&self, proof: RegExpExecProof) {
        let at = self
            .entries
            .iter()
            .position(|entry| {
                entry
                    .get()
                    .is_none_or(|old| old.shape == proof.shape || !old.cell.holds())
            })
            .unwrap_or_else(|| {
                let at = usize::from(self.next.get()) % EXEC_PROOFS;
                self.next.set(((at + 1) % EXEC_PROOFS) as u8);
                at
            });
        self.entries[at].set(Some(proof));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct RegExpExecProof {
    pub(super) shape: u32,
    pub(super) cell: crate::heap::ChainCell,
    exec_slot: usize,
}

/// An exec result's `index`, `input` and `groups` layout. `anchor` is an object of that
/// shape that keeps it alive; the slots locate each property in it.
#[derive(Clone, Copy)]
pub(super) struct RegExpResultTemplate {
    pub(super) anchor: Value,
    index_slot: usize,
    input_slot: usize,
    groups_slot: usize,
}

/// Where an exec result's `index`, `input` and `groups` sit in its recorded layout.
#[derive(Clone, Copy)]
struct RegExpResultSlots {
    index: usize,
    input: usize,
    groups: usize,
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
        values[self.index] = index;
        values[self.input] = input;
        values[self.groups] = groups;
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

/// Receiver and `RegExp.prototype` shapes verified by `regexp_builtin_receiver_matcher` to leave
/// exec, flags and every flag accessor builtin. Shapes are immutable and every key or
/// attribute change, accessor functions included, moves an object to a new shape, so the proof
/// holds while both shapes match; only the data property `exec`, at `exec_slot` of the
/// prototype, is reread.
#[derive(Clone, Copy)]
pub(super) struct RegExpBuiltinLayout {
    /// The realm whose `RegExp.prototype` (`prototype_object`) the proof was made for.
    realm: Value,
    prototype_object: Value,
    receiver: u32,
    prototype: u32,
    exec_slot: u32,
}

/// A RegExp receiver shape and `RegExp.prototype` shape that together prove `symbol` absent
/// from the receiver and an own data property of the prototype at `slot`. Shapes hold
/// attributes, so the proof holds while both match; the slot's value is reread.
pub(super) struct RegExpSymbolLayout {
    /// The realm whose `RegExp.prototype` (`prototype_object`) the proof was made for.
    realm: Value,
    prototype_object: Value,
    symbol: Value,
    receiver: u32,
    prototype: u32,
    slot: u32,
    /// Published while the method and `exec` read at these shapes are the builtins' (`steady_layouts_proven`).
    steady: Option<crate::heap::PrototypeValueWatch>,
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
            return Ok(JsString::from_text(&meta.flags.text()));
        }
        let atom = self.intern_atom("flags");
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
        index + 2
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

fn escape_regexp_string(input: &JsString) -> JsString {
    let units = input.units();
    let mut escaped = String::new();
    let mut index = 0;
    while let Some(unit) = units.get(index) {
        if (HIGH_SURROGATE_START..=HIGH_SURROGATE_END).contains(&unit)
            && units
                .get(index + 1)
                .is_some_and(|next| (LOW_SURROGATE_START..=LOW_SURROGATE_END).contains(&next))
        {
            let scalar = 0x1_0000
                + ((u32::from(unit) - u32::from(HIGH_SURROGATE_START)) << 10)
                + u32::from(units.at(index + 1))
                - u32::from(LOW_SURROGATE_START);
            if let Some(character) = char::from_u32(scalar) {
                escape_regexp_character(&mut escaped, character, index == 0);
            }
            index += 2;
        } else if (HIGH_SURROGATE_START..=LOW_SURROGATE_END).contains(&unit) {
            escaped.push_str(&format!("\\u{unit:04x}"));
            index += 1;
        } else {
            if let Some(character) = char::from_u32(u32::from(unit)) {
                escape_regexp_character(&mut escaped, character, index == 0);
            }
            index += 1;
        }
    }
    JsString::from(escaped)
}

fn escape_regexp_character(output: &mut String, character: char, first: bool) {
    if first && character.is_ascii_alphanumeric() {
        output.push_str(&format!("\\x{:02x}", u32::from(character)));
    } else if let Some(escape) = regexp_escape_control(character) {
        output.push_str(escape);
    } else if "^$\\.*+?()[]{}|/".contains(character) {
        output.push('\\');
        output.push(character);
    } else if ",-=<>#&!%:;@~'`\"".contains(character) || character == ' ' {
        output.push_str(&format!("\\x{:02x}", u32::from(character)));
    } else if character.is_control() || character.is_whitespace() || character == '\u{FEFF}' {
        if u32::from(character) <= 0xFF {
            output.push_str(&format!("\\x{:02x}", u32::from(character)));
        } else {
            output.push_str(&format!("\\u{:04x}", u32::from(character)));
        }
    } else {
        output.push(character);
    }
}

fn regexp_escape_control(character: char) -> Option<&'static str> {
    match character {
        '\n' => Some("\\n"),
        '\r' => Some("\\r"),
        '\t' => Some("\\t"),
        '\u{000B}' => Some("\\v"),
        '\u{000C}' => Some("\\f"),
        _ => None,
    }
}

/// A RegExp's flags (its [[OriginalFlags]]) as the set of letters they name. A valid flags
/// string names each letter of `REGEXP_FLAG_ACCESSORS` at most once and nothing observes the
/// order it was written in, so the set is the whole fact: bit `index` is the letter of
/// accessor `index`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegExpFlags(u8);

const _: () = assert!(REGEXP_FLAG_ACCESSORS.len() <= u8::BITS as usize);

impl RegExpFlags {
    pub(crate) const HAS_INDICES: Self = Self::letter('d');
    pub(crate) const GLOBAL: Self = Self::letter('g');
    pub(crate) const STICKY: Self = Self::letter('y');
    /// Either Unicode mode: `u`, or `v` (unicodeSets).
    const UNICODE_MODES: Self = Self::letter('u').with(Self::letter('v'));

    /// The flag of `REGEXP_FLAG_ACCESSORS[index]`.
    pub(crate) const fn at(index: usize) -> Self {
        Self(1 << index)
    }

    const fn letter(letter: char) -> Self {
        let mut index = 0;
        while index < REGEXP_FLAG_ACCESSORS.len() {
            if REGEXP_FLAG_ACCESSORS[index].2 == letter {
                return Self::at(index);
            }
            index += 1;
        }
        panic!("not a RegExp flag letter")
    }

    /// The set a flags string names, or `None` when it names an unknown letter or one twice.
    pub(crate) fn of(text: &str) -> Option<Self> {
        text.chars().try_fold(Self(0), |flags, letter| {
            let index = REGEXP_FLAG_ACCESSORS
                .iter()
                .position(|(_, _, flag)| *flag == letter)?;
            (!flags.contains(Self::at(index))).then(|| flags.with(Self::at(index)))
        })
    }

    /// The set of flags a compiled matcher was built from: compilation validated `text`.
    pub(crate) fn validated(text: &str) -> Self {
        Self::of(text).expect("compiled RegExp flags are valid")
    }

    #[inline(always)]
    pub(crate) const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline(always)]
    pub(crate) const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    #[inline(always)]
    pub(crate) const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    pub(crate) const fn unicode_mode(self) -> bool {
        self.intersects(Self::UNICODE_MODES)
    }

    /// The flags' letters in accessor order, the order the `flags` getter spells them.
    #[quench_macros::test_visible]
    pub(crate) fn text(self) -> String {
        REGEXP_FLAG_ACCESSORS
            .iter()
            .enumerate()
            .filter(|(index, _)| self.contains(Self::at(*index)))
            .map(|(_, (_, _, letter))| *letter)
            .collect()
    }
}

pub(super) const REGEXP_FLAG_ACCESSORS: &[(&str, Native, char)] = &[
    ("hasIndices", Native::RegExpHasIndices, 'd'),
    ("global", Native::RegExpGlobal, 'g'),
    ("ignoreCase", Native::RegExpIgnoreCase, 'i'),
    ("multiline", Native::RegExpMultiline, 'm'),
    ("dotAll", Native::RegExpDotAll, 's'),
    ("unicode", Native::RegExpUnicode, 'u'),
    ("unicodeSets", Native::RegExpUnicodeSets, 'v'),
    ("sticky", Native::RegExpSticky, 'y'),
];

/// What is known of a pattern's validity when its matcher is compiled. A literal's pattern
/// passed its program's early errors (`compile::early::regexp_early_error`), and a snapshot's
/// was compiled once already, so neither is validated again; any other pattern is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PatternValidity {
    EarlyChecked,
    Unchecked,
}
