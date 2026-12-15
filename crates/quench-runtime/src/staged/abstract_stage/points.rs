//! What records an abstract word may name, and in which of the forms a reference takes on its way
//! from a register to a load: a tagged reference (`Value`), its record id (`Id`), the id scaled by
//! the record size (`Scaled`), and an address in the record table (`Record`) at a byte delta from
//! the record's start. The forms follow the rows' own decoding (`object::direct_object_record`:
//! mask the tag, scale, add the table's base), so a load's address names its record's site.

use crate::bytecode::Atom;
use super::super::Table;
use super::super::abstract_word::AbstractWord;
use quench_facts::ids::TextId;
use crate::typed_ir::{IntRange, Reals};
use std::sync::Arc;

/// An interned set of sites, or of texts for a `Form::Strings`; 0 is the empty set.
pub type SiteSet = u32;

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
    Record(Option<i64>, SiteSet),
    Table(Table),
    String(TextId),
    Strings(SiteSet),
}

/// The records a word may name and the form it names them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Points {
    set: SiteSet,
    form: Form,
}

impl Points {
    pub const NONE: Self = Self {
        set: 0,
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
            form: Form::Record(Some(delta), 0),
        }
    }

    pub const fn table(table: Table) -> Self {
        Self {
            set: 0,
            form: Form::Table(table),
        }
    }

    /// A string constant's text id. Texts never enter the set of record sites.
    pub(crate) const fn string(text: TextId) -> Self {
        Self {
            set: 0,
            form: Form::String(text),
        }
    }

    pub const fn set(self) -> SiteSet {
        if matches!(self.form, Form::Mixed) { 0 } else { self.set }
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
            (Form::Record(Some(delta), 0), Some(bits)) => {
                self.with(Form::Record(Some(delta + sign * bits as i64), 0))
            }
            (Form::Record(..), _) => self.with(Form::Record(None, 0)),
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

/// The site sets, interned: set 0 is empty, and each other set is its sorted members.
pub(super) struct Interner {
    sets: Vec<Arc<[Site]>>,
    index: std::collections::HashMap<Arc<[Site]>, SiteSet>,
    /// The string sets (`Form::Strings`), interned alike, of text ids.
    texts: Vec<Arc<[TextId]>>,
    text_index: std::collections::HashMap<Arc<[TextId]>, SiteSet>,
}

impl Default for Interner {
    #[cold]
    fn default() -> Self {
        Self {
            sets: vec![Arc::default()],
            index: std::collections::HashMap::from([(Arc::default(), 0)]),
            texts: vec![Arc::from(Vec::<TextId>::new())],
            text_index: std::collections::HashMap::from([(Arc::from(Vec::<TextId>::new()), 0)]),
        }
    }
}

/// The id of the set of `members` among `sets`, adding it when new. Equal members share one id.
fn intern_in<T: Clone + Eq + std::hash::Hash>(
    sets: &mut Vec<Arc<[T]>>,
    index: &mut std::collections::HashMap<Arc<[T]>, SiteSet>,
    members: &[T],
) -> SiteSet {
    if let Some(&set) = index.get(members) {
        return set;
    }
    let set = sets.len() as SiteSet;
    let members: Arc<[T]> = Arc::from(members);
    sets.push(members.clone());
    index.insert(members, set);
    set
}

impl Interner {
    /// The analysis interns site sets once per compilation, off the per-operation path.
    #[cold]
    fn intern(&mut self, members: &[Site]) -> SiteSet {
        intern_in(&mut self.sets, &mut self.index, members)
    }

    #[cold]
    fn intern_texts(&mut self, members: &[TextId]) -> SiteSet {
        intern_in(&mut self.texts, &mut self.text_index, members)
    }

    #[cold]
    pub(super) fn one(&mut self, site: Site) -> SiteSet {
        self.intern(&[site])
    }

    pub(super) fn members(&self, set: SiteSet) -> &[Site] {
        &self.sets[set as usize]
    }

    /// The texts a string word may name. A singleton needs no allocation or lookup.
    fn strings<'a>(&'a self, points: &'a Points) -> Option<&'a [TextId]> {
        match &points.form {
            Form::String(text) => Some(std::slice::from_ref(text)),
            Form::Strings(set) => Some(&*self.texts[*set as usize]),
            _ => None,
        }
    }

    #[cold]
    fn union<T: Copy + Ord>(a: &[T], b: &[T]) -> Vec<T> {
        let mut members = Vec::with_capacity(a.len() + b.len());
        members.extend_from_slice(a);
        members.extend_from_slice(b);
        members.sort_unstable();
        members.dedup();
        members
    }

    /// Sites are alternatives, but only writes common to both paths survive.
    #[cold]
    fn common(&mut self, a: SiteSet, b: SiteSet) -> SiteSet {
        if a == b || a == 0 {
            return a;
        }
        if b == 0 {
            return b;
        }
        let mut common = self.members(a).to_vec();
        common.retain(|key| self.members(b).binary_search(key).is_ok());
        self.intern(&common)
    }

    /// Keep reachability across every join. Only compatible forms can also
    /// establish the complete set needed by a load or a direct call.
    #[cold]
    pub(super) fn join(&mut self, a: Points, b: Points) -> Points {
        if a == b {
            return a;
        }
        if let (Some(left), Some(right)) = (self.strings(&a), self.strings(&b)) {
            let texts = Self::union(left, right);
            return Points {
                set: 0,
                form: Form::Strings(self.intern_texts(&texts)),
            };
        }
        let form = match (a.form, b.form) {
            (Form::Record(x, left), Form::Record(y, right)) => {
                Form::Record(if x == y { x } else { None }, self.common(left, right))
            }
            (x, y) if x == y => x,
            _ if a.set == 0 && b.set == 0 => return Points::NONE,
            _ => Form::Mixed,
        };
        let set = match (a.set, b.set) {
            (0, set) | (set, 0) => set,
            (x, y) if x == y => x,
            (x, y) => self.intern(&Self::union(self.members(x), self.members(y))),
        };
        Points { set, form }
    }
}

impl super::Abstract {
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
            let keys = self.sets.members(*fields);
            if keys.binary_search(&atom.raw()).is_err() {
                *fields = self.sets.intern(&Interner::union(keys, &[atom.raw()]));
            }
        }
    }

    pub(in crate::staged) fn has_field(&self, value: AbstractValue, atom: Atom) -> bool {
        matches!(value.points.form, Form::Record(Some(0), fields)
            if self.sets.members(fields).binary_search(&atom.raw()).is_ok())
    }

    /// The possible text ids of a string or a join of strings.
    pub(in crate::staged) fn string_indices<'a>(
        &'a self,
        value: &'a AbstractValue,
    ) -> Option<&'a [TextId]> {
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
