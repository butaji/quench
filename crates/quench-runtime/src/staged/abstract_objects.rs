//! The abstract VM's objects: each allocation site's named properties as cells of the program's
//! store, each site's prototype link, and the prototype object a closure site's functions carry.
//! These are the VM's named read, store and definition run on sites instead of records
//! (field-sensitive inclusion points-to: Smaragdakis and Balatsouras, "Pointer Analysis", 2015).
//! A read joins the own cell with what the link reads, to the end of the chain: `undefined` there,
//! except an atom the realm's prototype at that end holds, which reads any value.

use crate::staged::abstract_half::AbstractHalf;
use crate::staged::ArenaStage;
use super::abstract_word::AbstractCond;
use crate::bytecode::Atom;
use quench_edge::Lattice;
use super::abstract_program::Location;
use super::abstract_errors::ErrorRecord;
use super::abstract_frame::{AbstractFrame, Slot, constant_word};
use super::abstract_stage::{Abstract, AbstractValue, Site};
use super::{Allocation, Constant, Frame, NamedStore};
use crate::bytecode::{FieldBase, FieldLookup, Register};
use crate::heap::Native;
use crate::typed_ir::Type;
use crate::vm::native_rows::Holder;
use crate::{ResidualProgram, Value, ValueType};
use std::collections::{BTreeMap, HashMap, HashSet};

mod delegation;
mod escape;
mod host_calls;
mod rest;
mod store;
mod views;
pub(super) use views::Contents;
pub use views::ViewAccess;

/// Where a site's records come from: an instruction's allocation, a construction's receiver, the
/// prototype object the functions of a closure site carry, a realm object a holder's rows
/// install on (`native_rows::GLOBAL_HOLDERS`), a realm function, a function's `arguments`, or a host
/// object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Position {
    Allocation(u32, u32),
    Construction(u32, u32),
    /// A length overload allocates its own backing at this construction site.
    View(u32, u32, Native, Option<Site>),
    Backing(Site),
    /// Different divisions of one loader call can instantiate different bodies.
    Chunk(u32, u32, u32),
    Prototype(Site),
    Intrinsic(Holder),
    Native(Native),
    /// The `arguments` object of a function's activations.
    Arguments(u32),
    Installed(u32),
    Rest(u32),
    /// An object of the host the closed program runs in (`abstract_host`).
    Host(super::abstract_host::HostObject),
}

/// The cell key of every element of an array site's records: no atom names it, since the atom
/// table is indexed below its length.
pub const ELEMENTS: Atom = Atom::from_raw(u32::MAX);

/// The cell key of a Date record's time value (its `[[DateValue]]` slot), which no atom names.
pub const TIME_VALUE: Atom = Atom::from_raw(u32::MAX - 2);

/// The program's objects as the solve knows them.
#[derive(Default)]
pub struct Objects {
    borders: HashMap<Site, Type>,
    key_rule: crate::bytecode::KeyRule,
    pub(super) views: HashMap<Site, views::View>,
    pub(super) virtual_views: crate::bitset::BitSet,
    pub(super) view_inputs: crate::bitset::BitSet,
    pub(super) exposed_view_prototype: bool,
    pub(super) unknown_array_iteration: bool,
    rest: HashMap<Site, Vec<Slot>>,
    pub(super) cells: BTreeMap<(Site, Atom), Slot>,
    rounds: crate::dataflow::Widening<(Site, Atom)>,
    pub(super) links: HashMap<Site, Slot>,
    descriptors: crate::bitset::BitSet,
    pub(super) modified: crate::bitset::BitSet,
    /// The atoms every record of a site holds as its own from its making on (a literal's shape,
    /// its definitions): a read of one is its own cell's alone.
    pub(super) definite: HashSet<(Site, Atom)>,
    /// The sites whose records code the solve does not see may hold (`Abstract::release`): their
    /// cells read any value.
    pub(super) released: crate::bitset::BitSet,
    /// The fewest elements every record of an array site holds from its making on, for a site no code has left a
    /// hole in or shrunk (`Abstract::dense_at`); its elements below that are all present.
    pub(super) lengths: HashMap<Site, u32>,
    /// The array sites a store past their elements, a removal or a length store may have left holes in or shrunk.
    pub(super) holey: Vec<Site>,
    /// The functions of released closures, which code the solve does not see may call with any
    /// arguments, not yet entered (`Abstract::take_released`).
    entries: Vec<u32>,
    callbacks: crate::bitset::BitSet,
    /// The one-instance cells initialized at every creation of a function's closures.
    initialized: Vec<Option<Vec<super::abstract_bindings::Stored>>>,
    captures: HashMap<Site, Vec<super::abstract_bindings::Binding>>,
    /// The sites whose values left the activation that made them: handed to a call, returned, or
    /// written to a cell (`Abstract::leak`). Their closures prove nothing about their activation.
    pub(super) leaked: crate::bitset::BitSet,
    /// Each literal site's atoms, in the order its registers hold their values.
    literals: Vec<Vec<Atom>>,
    /// Pool index to named property, excluding keys that may alias elements.
    pub(super) string_keys: Vec<Option<Atom>>,
    pub(super) prototype: Atom,
    pub(super) proto_atom: Atom,
    /// The atoms `undefined` and `null` name as keys.
    pub(super) nullish: [Atom; 2],
    pub(super) length: Atom,
    /// The atom `valueOf`: what a conversion of an object to a Number calls.
    pub(super) value_of: Atom,
    /// The program's atom texts, by atom: what a realm member's row names.
    pub(super) names: Vec<std::rc::Rc<str>>,
    /// The program set's texts, by text id: `None` where a text is not a string.
    pub(super) texts: Vec<Option<std::rc::Rc<str>>>,
    /// The atom `message`: the own field an Error record holds its message at (`abstract_errors`).
    pub(super) message: Atom,
    /// The sites that are Error records, by class: each holds its message at its record's `MESSAGE_WORD`.
    pub(super) errors: BTreeMap<Site, ErrorRecord>,
    /// The text of the empty string (`ProgramSet::empty_text`): the message of an Error record its construction gave none.
    pub(super) empty: Option<quench_facts::ids::TextId>,
}

pub(super) fn undefined() -> Slot {
    let (value, ty) = constant_word(Constant::untyped(Value::UNDEFINED));
    Slot { value, ty }
}

pub(super) fn object_types() -> Type {
    Type::language(ValueType::Object).join(Type::language(ValueType::Function))
}

/// Whether every value `slot` holds is a record of a site it names, or `null` or `undefined`,
/// whose named access raises, so the access goes on only on a record.
pub(super) fn records(stage: &Abstract, slot: Slot) -> bool {
    slot.ty.is_subtype(object_types().join(Type::NULLISH)) && !stage.sites(slot.value).is_empty()
}

impl Abstract {
    /// The site of the records `position` makes by `allocation`, interned once per position.
    #[cold]
    pub(super) fn site_at(&mut self, position: Position, allocation: Allocation) -> Site {
        let next = self.sites.len() as Site;
        let site = *self.site_index.entry(position).or_insert(next);
        if site == next {
            self.sites.push((position, allocation));
        }
        site
    }

    /// The VM's named read of `atom` from `base`: any value where `base` may be no record of a
    /// known site, or a step the stage did not run may have written any cell.
    #[cold]
    pub fn named_load(&mut self, base: Slot, atom: Atom) -> Slot {
        self.read_field(base, atom, &[])
    }

    #[cold]
    pub(super) fn read_field(&mut self, base: Slot, atom: Atom, stored: &[super::abstract_bindings::Stored]) -> Slot {
        // A read from `null` or `undefined` raises: it reads nothing.
        if base.ty.is_subtype(Type::NULLISH) {
            return Slot::UNSET;
        }
        if let Some(read) = self.primitive_load(base, atom) {
            return read;
        }
        if self.escaped() || !records(self, base) {
            return Slot::ANY;
        }
        let mut seen = Vec::new();
        let sites = self.sites(base.value).to_vec();
        sites.into_iter().fold(Slot::UNSET, |read, site| {
            let one = self.initialized_field(base.value, site, atom, stored)
                .unwrap_or_else(|| self.delegated_load(base, site, atom, stored, &mut seen));
            read.join(self, one)
        })
    }

    /// A named read from a String or a Number, which has no own property but a String's `length` and indices: the
    /// length an int32 at least 0, any other atom what its realm prototype (`String.prototype`, `Number.prototype`)
    /// holds, read through its holder's site as from a record linked to it. `None` where `base` may be another value.
    #[cold]
    fn primitive_load(&mut self, base: Slot, atom: Atom) -> Option<Slot> {
        let string = Type::language(ValueType::String);
        let holder = [(string, Holder::StringPrototype), (Type::NUMBER, Holder::NumberPrototype)]
            .into_iter()
            .find(|&(kind, _)| base.ty != Type::NEVER && base.ty.is_subtype(kind))?;
        if holder.0 == string && atom == self.objects.length {
            return crate::typed_ir::IntRange::bounds(0, i64::from(i32::MAX)).map(Slot::of_ints);
        }
        if self.escaped() {
            return Some(Slot::ANY);
        }
        let site = self.holder_site(holder.1);
        Some(self.site_load(site, atom, &mut Vec::new(), &[]))
    }

    /// The read of `atom` from the records of `site`: its own cell, then what its link reads. A
    /// cell `stored` proves present is the whole read.
    #[cold]
    pub(super) fn site_load(
        &mut self,
        site: Site,
        atom: Atom,
        seen: &mut Vec<Site>,
        stored: &[super::abstract_bindings::Stored],
    ) -> Slot {
        if seen.contains(&site) {
            return Slot::UNSET;
        }
        seen.push(site);
        if self.objects.released.contains(site as usize) {
            return Slot::ANY;
        }
        let (position, allocation) = self.sites[site as usize];
        let own = self.own(site, atom);
        if self.objects.definite.contains(&(site, atom))
            || self.proven_field(site, atom, stored)
            || self.messageless(site, atom)
        {
            return own;
        }
        let inherited = match self.objects.links.get(&site).copied() {
            Some(link) if records(self, link) => {
                let links = self.sites(link.value).to_vec();
                links.into_iter().fold(Slot::UNSET, |read, at| {
                    let one = self.site_load(at, atom, seen, stored);
                    read.join(self, one)
                })
            }
            // No value reached the link yet: nothing is read through it yet either.
            Some(link) if link.ty == Type::NEVER => Slot::UNSET,
            Some(_) => Slot::ANY,
            None => self.chain_end(site, (position, allocation), atom, seen, stored),
        };
        own.join(self, inherited)
    }

    /// What `site`'s cell of `atom` holds, joined with what a store of a key the solve does not
    /// know wrote there (`ANY_KEY`).
    pub(super) fn own(&mut self, site: Site, atom: Atom) -> Slot {
        self.watch_field(site, atom);
        let cell = |key| self.objects.cells.get(&(site, key)).copied();
        let own = cell(atom).unwrap_or(Slot::UNSET);
        match cell(super::abstract_keys::ANY_KEY) {
            Some(any) => own.join(self, any),
            None => own,
        }
    }

    /// One of `base`'s elements, or `undefined` past them.
    pub fn element_of(&mut self, base: Slot) -> Slot {
        let read = self.named_load(base, ELEMENTS);
        read.join(self, undefined())
    }

    /// `base`'s element at `key`: where `key` lies below its fewest elements (`within_elements`) an own
    /// element of each record, which shadows its prototypes; else `element_of`.
    pub fn element_at(&mut self, base: Slot, key: Slot) -> Slot {
        if !self.within_elements(base, key) {
            return self.element_of(base);
        }
        let sites = self.sites(base.value).to_vec();
        sites.into_iter().fold(Slot::UNSET, |read, site| {
            let own = self.own(site, ELEMENTS);
            read.join(self, own)
        })
    }

    /// Whether `key` is an int32 below the fewest elements every record of `base` holds with no hole below them
    /// (`dense_at`).
    pub(super) fn within_elements(&self, base: Slot, key: Slot) -> bool {
        let range = key.integer_range();
        let sites = match records(self, base) && !self.escaped() {
            true => self.sites(base.value),
            false => &[],
        };
        let fewest = sites.iter().map(|&site| self.dense_at(site)).min().flatten();
        matches!((range, fewest), (Some(range), Some(fewest)) if range.min >= 0 && range.max < i64::from(fewest))
    }

    /// The fewest elements every record of `site` holds, all present: `None` where code may have left a hole in or
    /// shrunk its records, or code the solve does not see holds them.
    pub(super) fn dense_at(&self, site: Site) -> Option<u32> {
        let kept = !self.objects.holey.contains(&site) && !self.objects.released.contains(site as usize);
        kept.then(|| self.objects.lengths.get(&site).copied()).flatten()
    }

    /// Records that the records of `site` hold at least `length` elements from their making on, none a hole.
    pub(super) fn made_dense(&mut self, record: Slot, length: u32) {
        for site in self.sites(record.value).to_vec() {
            let least = self.objects.lengths.get(&site).map_or(length, |&known| known.min(length));
            self.objects.lengths.insert(site, least);
        }
    }

    /// Records that code may have left holes in, or shrunk, the records `base` may be.
    pub(super) fn holed(&mut self, base: Slot) {
        for site in self.sites(base.value).to_vec() {
            if self.objects.lengths.contains_key(&site) && !self.objects.holey.contains(&site) {
                self.objects.holey.push(site);
                self.mark_grown();
            }
        }
    }

    /// The receiver construction `at` (function, pc) makes for the closures `callee` names: a
    /// record of the construction's site, linked to what each closure's `prototype` reads.
    #[cold]
    pub fn constructed(&mut self, at: (u32, u32), callee: Slot) -> Slot {
        let site = self.site_at(Position::Construction(at.0, at.1), Allocation::Empty);
        let link = self.named_load(callee, self.objects.prototype);
        let old = self
            .objects
            .links
            .get(&site)
            .copied()
            .unwrap_or(Slot::UNSET);
        let new = old.join(self, link);
        if new != old {
            self.objects.links.insert(site, new);
            self.changed(Location::Object(site));
            if self.objects.released.contains(site as usize) {
                self.release([link]);
            }
        }
        let value = self.record_of(site, super::abstract_word::AbstractWord::TOP);
        Slot {
            value,
            ty: Type::language(ValueType::Object),
        }
    }

    /// Populate the literal and prove whether its initial fields require no
    /// stores. Only typed tables treat a nil field as an absent key.
    #[cold]
    fn literal(&mut self, record: Slot, site: u32, values: impl ExactSizeIterator<Item = Slot>) -> bool {
        let shape = site as usize;
        if self.objects.literals.get(shape).map(Vec::len) != Some(values.len()) {
            self.release(values);
            return false;
        }
        let mut empty = self.objects.key_rule == crate::bytecode::KeyRule::TypedValue;
        for (index, value) in values.enumerate() {
            let atom = self.objects.literals[shape][index];
            empty &= value.ty == Type::language(ValueType::Undefined);
            self.define(record, atom, value);
        }
        empty
    }
}

impl AbstractFrame {
    /// The base a named read's lookup reads from: a register, `this`, or a local slot.
    fn base(&mut self, stage: &mut Abstract, base: FieldBase) -> Slot {
        match (base.register_index(), base.local_index()) {
            (Some(register), _) => self.slot(register),
            _ if base == FieldBase::THIS => self.this,
            (None, Some(slot)) => self.local_read(stage, slot),
            (None, None) => Slot::ANY,
        }
    }

    /// The objects an allocation writes at once: a literal's registers as its atoms' cells.
    #[cold]
    fn fill(&self, stage: &mut Abstract, record: Slot, allocation: Allocation) -> bool {
        match allocation {
            Allocation::ObjectPair {
                site,
                first,
                second,
            } => {
                return stage.literal(record, site, [first, second].into_iter().map(|r| self.slot(r)));
            }
            Allocation::ObjectLiteral { site, window } => {
                let values = (0..window.count).map(|at| self.slot(window.base.offset(at)));
                return stage.literal(record, site, values);
            }
            Allocation::ArrayOf { elements, .. } => {
                for register in elements.registers() {
                    stage.named_store(record, ELEMENTS, self.slot(*register));
                }
            }
            Allocation::ConstArray { .. } | Allocation::Template { .. } => {
                stage.store_property(record, ELEMENTS, Slot::ANY, true);
            }
            Allocation::Empty { .. } |
            Allocation::Array { .. } |
            Allocation::RegExp { .. } |
            Allocation::Closure { .. } |
            Allocation::Concat { .. } => {}
        }
        allocation.empty_kind().is_some()
    }
}

/// A row its plan leaves takes the abstract VM's read and store in place; an element access is
/// the access of an array site's elements cell, a read past them `undefined`.
impl<T: AbstractHalf<Word = AbstractValue, Cond = AbstractCond, Miss = ()> + ArenaStage> super::NumericFrame<T> for AbstractFrame {
    fn field_load(
        &mut self,
        stage: &mut T,
        lookup: FieldLookup,
        destination: Register,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        let read = match lookup {
            FieldLookup::Atom { atom, base, .. } => {
                let base = self.base(stage, base);
                let read = stage.reading(self.at.1, |s| s.read_field(base, atom, &self.stored));
                if stage.before_write(base, atom, self.at) {
                    self.effect = Some(super::abstract_frame::Effect::Constant(crate::Value::UNDEFINED));
                    let absent = undefined();
                    return Some((absent.value, absent.ty));
                }
                self.effect = Some(stage.field_read(base, atom, destination, read));
                read
            }
            FieldLookup::Site(_) => Slot::ANY,
        };
        Some((read.value, read.ty))
    }

    fn field_store(&mut self, stage: &mut T, store: NamedStore) -> Option<AbstractValue> {
        let stage = stage.abstract_half();
        let base = store.object.map_or(self.this, |object| self.slot(object));
        self.effect = Some(super::abstract_frame::Effect::Field {
            base,
            atom: store.atom,
            access: super::abstract_frame::Access::Store(store.value),
        });
        stage.writing(self.at.1, |s| s.named_store(base, store.atom, self.slot(store.value)));
        self.remember_field(stage, store.object, store.atom);
        Some(AbstractValue::TOP)
    }
}

/// An allocation is a record of its site (`Abstract::allocate`); a closure is a function, a
/// concatenation a string, any other literal an object.
impl<T: AbstractHalf<Word = AbstractValue, Cond = AbstractCond, Miss = ()>> super::AllocationFrame<T> for AbstractFrame {
    fn allocate_value(
        &mut self,
        stage: &mut T,
        destination: Register,
        allocation: super::Allocation,
        _proof: <T as crate::staged::Stage>::Proof,
    ) -> Option<AbstractValue> {
        let stage = stage.abstract_half();
        let value = stage.allocate(self.at, allocation);
        let ty = match allocation {
            Allocation::Closure { function } => {
                stage.closure_created(function, &self.stored);
                if let &[site] = stage.sites(value) {
                    stage.capture_slots(site, self.at.0, &self.stored);
                }
                Type::language(ValueType::Function)
            }
            Allocation::Concat { .. } => Type::language(ValueType::String),
            Allocation::Empty { .. } |
            Allocation::Array { .. } |
            Allocation::ArrayOf { .. } |
            Allocation::RegExp { .. } |
            Allocation::ConstArray { .. } |
            Allocation::ObjectPair { .. } |
            Allocation::ObjectLiteral { .. } |
            Allocation::Template { .. } => Type::language(ValueType::Object),
        };
        let empty = self.fill(stage, Slot { value, ty }, allocation);
        if let &[site] = stage.sites(value) {
            if empty || stage.static_descriptor(site) {
                self.effect = Some(super::abstract_frame::Effect::EmptyRecord(site));
            } else if matches!(allocation, Allocation::Array { .. } | Allocation::ArrayOf { .. }) {
                self.effect = Some(super::abstract_frame::Effect::Allocated(site));
            }
        }
        self.write(stage, destination, value, ty);
        Some(value)
    }

    /// An element definition stores the value whose register the row read last (`Frame::tagged`).
    fn define_element(
        &mut self,
        stage: &mut T,
        array: AbstractValue,
        _index: u32,
        value: AbstractValue,
    ) -> Option<()> {
        let stage = stage.abstract_half();
        let value = self
            .tagged
            .filter(|slot| slot.value == value)
            .unwrap_or(Slot { value, ..Slot::ANY });
        let array = Slot {
            value: array,
            ty: Type::language(ValueType::Object),
        };
        self.effect = Some(super::abstract_frame::Effect::Element {
            base: array,
            bounded: true,
            write: Some(value),
        });
        stage.store_property(array, ELEMENTS, value, true);
        Some(())
    }
}
