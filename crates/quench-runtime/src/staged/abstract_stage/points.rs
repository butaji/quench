//! What records an abstract word may name, and in which of the forms a reference takes on its way
//! from a register to a load: a tagged reference (`Value`), its record id (`Id`), the id scaled by
//! the record size (`Scaled`), and an address in the record table (`Record`) at a byte delta from
//! the record's start. The forms follow the rows' own decoding (`object::direct_object_record`:
//! mask the tag, scale, add the table's base), so a load's address names its record's site.

use super::super::Table;
use super::super::abstract_word::AbstractWord;
use crate::typed_ir::{IntRange, Reals};

/// An interned set of sites; 0 is the empty set.
pub type SiteSet = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Form {
    None,
    Value,
    Id,
    Scaled,
    RecordsBase,
    Record(Option<i64>),
    Table(Table),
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
            form: Form::Record(Some(delta)),
        }
    }

    /// The base of the object record table.
    pub const RECORDS_BASE: Self = Self {
        set: 0,
        form: Form::RecordsBase,
    };

    pub const fn table(table: Table) -> Self {
        Self {
            set: 0,
            form: Form::Table(table),
        }
    }

    pub const fn set(self) -> SiteSet {
        self.set
    }

    /// The byte delta into the record an address names, where it names one at a known delta.
    pub const fn delta(self) -> Option<i64> {
        match self.form {
            Form::Record(delta) => delta,
            _ => None,
        }
    }

    fn with(self, form: Form) -> Self {
        Self { form, ..self }
    }

    /// The sum of two words: a scaled id plus the table's base is its record's address, and an
    /// address plus a word is an address further into that record.
    pub fn add(a: Self, b: Self, word_a: super::AbstractWord, word_b: super::AbstractWord) -> Self {
        match (a.form, b.form) {
            (Form::Scaled, Form::RecordsBase) => a.with(Form::Record(Some(0))),
            (Form::RecordsBase, Form::Scaled) => b.with(Form::Record(Some(0))),
            (Form::Record(_), Form::None) => a.offset_by(word_b, 1),
            (Form::None, Form::Record(_)) => b.offset_by(word_a, 1),
            _ => Self::NONE,
        }
    }

    /// An address moved by `sign` times `word`: a known delta where the word is a constant.
    pub fn offset_by(self, word: super::AbstractWord, sign: i64) -> Self {
        match (self.form, word.as_constant()) {
            (Form::Record(Some(delta)), Some(bits)) => {
                self.with(Form::Record(Some(delta + sign * bits as i64)))
            }
            (Form::Record(_), _) => self.with(Form::Record(None)),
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
    sets: Vec<Vec<Site>>,
    index: std::collections::HashMap<Vec<Site>, SiteSet>,
}

impl Default for Interner {
    #[cold]
    fn default() -> Self {
        Self {
            sets: vec![vec![]],
            index: std::collections::HashMap::from([(vec![], 0)]),
        }
    }
}

impl Interner {
    /// The analysis interns site sets once per compilation, off the per-operation path.
    #[cold]
    fn intern(&mut self, members: Vec<Site>) -> SiteSet {
        if let Some(&set) = self.index.get(&members) {
            return set;
        }
        let set = self.sets.len() as SiteSet;
        self.sets.push(members.clone());
        self.index.insert(members, set);
        set
    }

    #[cold]
    pub(super) fn one(&mut self, site: Site) -> SiteSet {
        self.intern(vec![site])
    }

    pub(super) fn members(&self, set: SiteSet) -> &[Site] {
        &self.sets[set as usize]
    }

    /// The points of either of two paths: the union of their sites where they name them in one
    /// form, else nothing known.
    #[cold]
    pub(super) fn join(&mut self, a: Points, b: Points) -> Points {
        if a == b {
            return a;
        }
        let form = match (a.form, b.form) {
            (Form::Record(x), Form::Record(y)) => Form::Record(if x == y { x } else { None }),
            (x, y) if x == y => x,
            _ => return Points::NONE,
        };
        let mut members = self.members(a.set).to_vec();
        members.extend_from_slice(self.members(b.set));
        members.sort_unstable();
        members.dedup();
        Points {
            set: self.intern(members),
            form,
        }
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
