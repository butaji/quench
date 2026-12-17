//! What records an abstract word may name, and in which of the forms a reference takes on its way
//! from a register to a load: a tagged reference (`Value`), its record id (`Id`), the id scaled by
//! the record size (`Scaled`), and an address in the record table (`Record`) at a byte delta from
//! the record's start. The forms follow the rows' own decoding (`object::direct_object_record`:
//! mask the tag, scale, add the table's base), so a load's address names its record's site.

use super::super::Table;
use super::super::abstract_word::AbstractWord;
use crate::bytecode::Atom;
use crate::typed_ir::{IntRange, Reals};
use quench_facts::ids::TextId;
use std::sync::Arc;

use quench_edge::{Id, id};

/// Alternatives flow by union. Definite writes flow by intersection.
pub type SiteSet = Id<id::SiteSet>;
type FieldSet = Id<id::FieldSet>;
type TextSet = Id<id::TextSet>;
const NO_SITES: SiteSet = SiteSet::from_raw(0);
const NO_FIELDS: FieldSet = FieldSet::from_raw(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Form {
    None,
    /// Some alternatives name sites but the set is not a proof of identity.
    /// Only escape traversal may use these edges.
    Mixed,
    Value,
    Id,
    Scaled,
    // Alongside the byte offset, the fields written through this reference
    // on every path. Two instances at one site need not have the same fields.
    Record(Option<i64>, FieldSet),
    Table(Table),
    Ascii,
    /// A guest float, even when its numerical value is integral.
    Float,
    String(TextId),
    Strings(TextSet),
}

/// The records a word may name and the form it names them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Points {
    set: SiteSet,
    form: Form,
}

impl Points {
    pub(in crate::staged) const FLOAT: Self = Self { set: NO_SITES, form: Form::Float };
    pub const ASCII: Self = Self { set: NO_SITES, form: Form::Ascii };
    pub const NONE: Self = Self {
        set: NO_SITES,
        form: Form::None,
    };

    /// A tagged reference to a record of one of `set`'s sites.
    pub const fn value(set: SiteSet) -> Self {
        Self {
            set,
            form: Form::Value,
        }
    }

    /// The address `delta` bytes into a record of one of `set`'s sites.
    pub const fn record(set: SiteSet, delta: i64) -> Self {
        Self {
            set,
            form: Form::Record(Some(delta), NO_FIELDS),
        }
    }

    pub const fn table(table: Table) -> Self {
        Self {
            set: NO_SITES,
            form: Form::Table(table),
        }
    }

    /// A string constant's text id. Texts never enter the set of record sites.
    pub(crate) const fn string(text: TextId) -> Self {
        Self {
            set: NO_SITES,
            form: Form::String(text),
        }
    }

    pub const fn set(self) -> SiteSet {
        if matches!(self.form, Form::Mixed) {
            NO_SITES
        } else {
            self.set
        }
    }

    /// The byte delta into the record an address names, where it names one at a known delta.
    pub const fn delta(self) -> Option<i64> {
        match self.form {
            Form::Record(delta, _) => delta,
            _ => None,
        }
    }

    fn with(self, form: Form) -> Self {
        Self { form, ..self }
    }

    /// The sum of two words: an address plus a word is an address further into that record.
    pub fn add(a: Self, b: Self, word_a: super::AbstractWord, word_b: super::AbstractWord) -> Self {
        match (a.form, b.form) {
            (Form::Record(..), Form::None) => a.offset_by(word_b, 1),
            (Form::None, Form::Record(..)) => b.offset_by(word_a, 1),
            _ => Self::NONE,
        }
    }

    /// An address moved by `sign` times `word`: a known delta where the word is a constant.
    pub fn offset_by(self, word: super::AbstractWord, sign: i64) -> Self {
        match (self.form, word.as_constant()) {
            (Form::Record(Some(delta), NO_FIELDS), Some(bits)) => {
                self.with(Form::Record(Some(delta + sign * bits as i64), NO_FIELDS))
            }
            (Form::Record(..), _) => self.with(Form::Record(None, NO_FIELDS)),
            _ => Self::NONE,
        }
    }

    /// `or` of a reference's id or tagged word with a constant (its tag): the tagged reference.
    pub fn retag(a: Self, b: Self, _: super::AbstractWord, word_b: super::AbstractWord) -> Self {
        match (a.form, b.form, word_b.as_constant()) {
            (Form::Id | Form::Value, Form::None, Some(_)) => a.with(Form::Value),
            _ => Self::NONE,
        }
    }

    /// `and` of a tagged reference with a mask: its id where the mask keeps no tag bit.
    pub fn untag(a: Self, b: Self, _: super::AbstractWord, word_b: super::AbstractWord) -> Self {
        match (a.form, b.form, word_b.as_constant()) {
            (Form::Value | Form::Id, Form::None, Some(mask)) if mask <= u64::from(u32::MAX) => {
                a.with(Form::Id)
            }
            (Form::Value, Form::None, Some(_)) => a,
            _ => Self::NONE,
        }
    }

    /// An id times the record size.
    pub fn scaled(self) -> Self {
        match self.form {
            Form::Id => self.with(Form::Scaled),
            _ => Self::NONE,
        }
    }
}

/// Sorted sets share their storage and reverse index. Zero denotes the empty slice without allocating it.
struct Pool<T> {
    sets: Vec<Arc<[T]>>,
    index: rustc_hash::FxHashMap<Arc<[T]>, u32>,
}

impl<T> Default for Pool<T> {
    /// Built once per stage, when the stage is created.
    #[cold]
    fn default() -> Self {
        Self {
            sets: Vec::new(),
            index: Default::default(),
        }
    }
}

impl<T: Copy + Ord + std::hash::Hash> Pool<T> {
    #[cold]
    fn intern(&mut self, members: &[T]) -> u32 {
        if members.is_empty() {
            return 0;
        }
        if let Some(&set) = self.index.get(members) {
            return set;
        }
        let members: Arc<[T]> = Arc::from(members);
        self.sets.push(members.clone());
        let set = u32::try_from(self.sets.len()).expect("too many abstract sets");
        self.index.insert(members, set);
        set
    }

    fn get(&self, set: u32) -> &[T] {
        if set == 0 {
            &[]
        } else {
            &self.sets[set as usize - 1]
        }
    }
}

/// Sites and field names share interned storage when their sorted words coincide.
/// Their ids stay distinct even then. Texts keep their typed slice for string projections.
#[derive(Default)]
pub(super) struct Interner {
    words: Pool<u32>,
    texts: Pool<TextId>,
    // A join only borrows its inputs. Reuse the output space across the fixed-point iteration.
    word_buffer: Vec<u32>,
    text_buffer: Vec<TextId>,
}

impl Interner {
    #[cold]
    pub(super) fn one(&mut self, site: Site) -> SiteSet {
        SiteSet::from_raw(self.words.intern(&[site]))
    }

    pub(super) fn members(&self, set: SiteSet) -> &[Site] {
        self.words.get(set.raw())
    }

    fn fields(&self, set: FieldSet) -> &[u32] {
        self.words.get(set.raw())
    }

    fn insert_field(&mut self, set: FieldSet, atom: Atom) -> FieldSet {
        let keys = self.words.get(set.raw());
        let Err(at) = keys.binary_search(&atom.raw()) else {
            return set;
        };
        let next = &mut self.word_buffer;
        next.clear();
        next.reserve(keys.len() + 1);
        next.extend_from_slice(&keys[..at]);
        next.push(atom.raw());
        next.extend_from_slice(&keys[at..]);
        FieldSet::from_raw(self.words.intern(next))
    }

    /// The texts a string word may name. A singleton needs no allocation or lookup.
    fn strings<'a>(&'a self, points: &'a Points) -> Option<&'a [TextId]> {
        self.texts.strings(points)
    }
}

impl Pool<TextId> {
    fn strings<'a>(&'a self, points: &'a Points) -> Option<&'a [TextId]> {
        match &points.form {
            Form::String(text) => Some(std::slice::from_ref(text)),
            Form::Strings(set) => Some(self.get(set.raw())),
            _ => None,
        }
    }
}

impl Interner {
    fn union<T: Copy + Ord>(mut a: &[T], mut b: &[T], members: &mut Vec<T>) {
        members.clear();
        members.reserve(a.len() + b.len());
        while let (Some(&x), Some(&y)) = (a.first(), b.first()) {
            members.push(x.min(y));
            if x <= y {
                a = &a[1..];
            }
            if y <= x {
                b = &b[1..];
            }
        }
        members.extend_from_slice(a);
        members.extend_from_slice(b);
    }

    /// Sites are alternatives, but only writes common to both paths survive.
    #[cold]
    fn common(&mut self, a: FieldSet, b: FieldSet) -> FieldSet {
        if a == b || a == NO_FIELDS {
            return a;
        }
        if b == NO_FIELDS {
            return b;
        }
        let common = &mut self.word_buffer;
        common.clear();
        common.extend_from_slice(self.words.get(a.raw()));
        let other = self.words.get(b.raw());
        common.retain(|key| other.binary_search(key).is_ok());
        FieldSet::from_raw(self.words.intern(common))
    }

    /// Keep reachability across every join. Only compatible forms can also
    /// establish the complete set needed by a load or a direct call.
    #[cold]
    pub(super) fn join(&mut self, a: Points, b: Points) -> Points {
        if a == b {
            return a;
        }
        if let (Some(left), Some(right)) = (self.texts.strings(&a), self.texts.strings(&b)) {
            Self::union(left, right, &mut self.text_buffer);
            return Points {
                set: NO_SITES,
                form: Form::Strings(TextSet::from_raw(self.texts.intern(&self.text_buffer))),
            };
        }
        let form = match (a.form, b.form) {
            (Form::Record(x, left), Form::Record(y, right)) => {
                Form::Record(if x == y { x } else { None }, self.common(left, right))
            }
            (x, y) if x == y => x,
            _ if a.set == NO_SITES && b.set == NO_SITES => return Points::NONE,
            _ => Form::Mixed,
        };
        let set = match (a.set, b.set) {
            (NO_SITES, set) | (set, NO_SITES) => set,
            (x, y) if x == y => x,
            (x, y) => {
                Self::union(
                    self.words.get(x.raw()),
                    self.words.get(y.raw()),
                    &mut self.word_buffer,
                );
                SiteSet::from_raw(self.words.intern(&self.word_buffer))
            }
        };
        Points { set, form }
    }
}

impl super::Abstract {
    /// Keep the receiver form and its definite writes on a narrower edge.
    pub(in crate::staged) fn restrict_sites(&mut self, value: &mut AbstractValue, sites: &[Site]) {
        debug_assert!(sites.iter().all(|s| self.sites(*value).contains(s)));
        value.points.set = SiteSet::from_raw(self.sets.words.intern(sites));
    }

    /// The word naming a fresh record of `site`.
    pub fn record_of(&mut self, site: Site, word: AbstractWord) -> AbstractValue {
        AbstractValue {
            word,
            points: Points::record(self.sets.one(site), 0),
            reals: Reals::ANY,
            ints: IntRange::FULL,
        }
    }

    /// The sites `value` may name.
    pub fn sites(&self, value: AbstractValue) -> &[Site] {
        self.sets.members(value.points.set())
    }

    /// Any known record that could be handed to an opaque operation.
    pub(in crate::staged) fn reachable_sites(&self, value: AbstractValue) -> &[Site] {
        self.sets.members(value.points.set)
    }

    /// The values either of two paths reaches.
    pub fn join(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractValue {
        if a.word.is_bottom() {
            return b;
        }
        if b.word.is_bottom() {
            return a;
        }
        AbstractValue {
            word: a.word.join(b.word),
            points: self.sets.join(a.points, b.points),
            reals: a.reals().hull(b.reals()),
            ints: a.ints.join(b.ints),
        }
    }

    /// Copies, calls and returns carry this proof with the receiver. No
    /// other reference acquires it merely by naming the same allocation site.
    pub(in crate::staged) fn mark_field(&mut self, value: &mut AbstractValue, atom: Atom) {
        if let Form::Record(Some(0), fields) = &mut value.points.form {
            *fields = self.sets.insert_field(*fields, atom);
        }
    }

    pub(in crate::staged) fn has_field(&self, value: AbstractValue, atom: Atom) -> bool {
        matches!(value.points.form, Form::Record(Some(0), fields)
            if self.sets.fields(fields).binary_search(&atom.raw()).is_ok())
    }

    /// The possible text ids of a string or a join of strings.
    pub(in crate::staged) fn string_indices<'a>(&'a self, value: &'a AbstractValue) -> Option<&'a [TextId]> {
        self.sets.strings(&value.points)
    }
}

/// An allocation site: the (function, instruction) that makes a record, or a host intrinsic's own.
pub type Site = u32;

/// A word a row computes on: its bits and interval, the records it may name, and the Numbers it
/// may be where a row reads it as a binary64 (a constant's are its bits').
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AbstractValue {
    pub word: AbstractWord,
    pub points: Points,
    pub reals: Reals,
    /// The int32s the word's low 32 bits may hold where a row reads it as an int32, signed: the
    /// interval the unsigned word interval cannot keep across zero.
    pub ints: IntRange,
}

impl AbstractValue {
    pub const TOP: Self = Self::plain(AbstractWord::TOP);
    pub const BOTTOM: Self = Self::plain(AbstractWord::BOTTOM);

    /// A word that names no record.
    pub const fn plain(word: AbstractWord) -> Self {
        Self {
            word,
            points: Points::NONE,
            reals: Reals::ANY,
            ints: IntRange::FULL,
        }
    }

    /// A guest float proven at a value edge or by a row's result contract.
    /// A widened integer in a binary64 home must never acquire this proof.
    pub(in crate::staged) fn as_guest_float(self) -> Self {
        Self { points: Points::FLOAT, ..self }
    }

    /// A binary64 word of the Numbers `reals`: its bits where it is one Number.
    pub fn number(reals: Reals) -> Self {
        let single = reals.low == reals.high && !reals.nan && !reals.negative_zero;
        match single {
            true => Self::constant(reals.low.to_bits()),
            false => Self { reals, ..Self::TOP },
        }
    }

    /// The Numbers the word may be as a binary64.
    pub fn reals(self) -> Reals {
        match self.word.as_constant() {
            Some(bits) => Reals::of(f64::from_bits(bits)),
            None => self.reals,
        }
    }

    pub const fn constant(bits: u64) -> Self {
        Self::plain(AbstractWord::constant(bits))
    }
}

#[cfg(test)]
mod set_laws {
    use super::*;

    #[test]
    fn record_join_unions_sites_and_intersects_writes() {
        let mut sets = Interner::default();
        let mut inputs = Vec::new();
        for mask in 0..64u32 {
            let mut writes = NO_FIELDS;
            for key in (0..6).rev() {
                if mask & (1 << key) != 0 {
                    writes = sets.insert_field(writes, Atom::from_raw(key));
                    assert_eq!(sets.insert_field(writes, Atom::from_raw(key)), writes);
                }
            }
            inputs.push(Points {
                set: sets.one(mask),
                form: Form::Record(Some(0), writes),
            });
        }
        for &a in &inputs {
            assert_eq!(sets.join(a, a), a);
            for &b in &inputs {
                let joined = sets.join(a, b);
                assert_eq!(sets.join(b, a), joined);
                let x = sets.members(a.set)[0];
                let y = sets.members(b.set)[0];
                assert_eq!(joined.form, inputs[(x & y) as usize].form);
                let sites = sets.members(joined.set());
                assert_eq!(sites.len(), if x == y { 1 } else { 2 });
                assert_eq!(sites[0], x.min(y));
                assert_eq!(sites.last(), Some(&x.max(y)));
            }
        }
    }

    #[test]
    fn text_alternatives_and_escaped_sites_keep_separate_proofs() {
        let mut sets = Interner::default();
        let text = |i| Points::string(TextId::from_raw(i));
        let pair = sets.join(text(7), text(3));
        let three = sets.join(pair, text(5));
        let other = sets.join(text(5), text(7));
        assert_eq!(sets.join(other, text(3)), three);
        assert_eq!(sets.join(pair, other), three);
        assert_eq!(
            sets.strings(&three).unwrap(),
            &[TextId::from_raw(3), TextId::from_raw(5), TextId::from_raw(7)]
        );
        assert!(sets.members(three.set()).is_empty());
        let value = Points::value(sets.one(3));
        let mixed = sets.join(value, three);
        assert_eq!(mixed.set(), NO_SITES);
        assert_eq!(sets.members(mixed.set), &[3]);
        assert_eq!(sets.strings(&mixed), None);
    }
}
