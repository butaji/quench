//! The abstract VM's objects: each allocation site's named properties as cells of the program's
//! store, each site's prototype link, and the prototype object a closure site's functions carry.
//! These are the VM's named read, store and definition run on sites instead of records
//! (field-sensitive inclusion points-to: Smaragdakis and Balatsouras, "Pointer Analysis", 2015).
//! A read joins the own cell with what the link reads, to the end of the chain: `undefined` there,
//! except an atom the realm's prototype at that end holds, which reads any value.

use crate::bytecode::Atom;
use quench_edge::Lattice;
use super::abstract_program::Location;
use super::abstract_errors::ErrorRecord;
use super::abstract_frame::{AbstractFrame, Slot, constant_word};
use super::abstract_stage::{Abstract, Site};
use super::Allocation;
use super::Constant;
use crate::heap::Native;
use crate::typed_ir::Type;
use crate::vm::native_rows::Holder;
use crate::{ResidualProgram, Value, ValueType};
use std::collections::{BTreeMap, HashMap};

mod delegation;
mod escape;
mod frame;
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
    indices: HashMap<Site, delegation::Indices>,
    key_rule: crate::bytecode::KeyRule,
    pub(super) views: HashMap<Site, views::View>,
    pub(super) virtual_views: crate::bitset::BitSet,
    pub(super) view_inputs: crate::bitset::BitSet,
    pub(super) exposed_view_prototype: bool,
    pub(super) unknown_array_iteration: bool,
    /// An observer can distinguish a successful match from a pure string operation.
    pub(super) regexp_observed: bool,
    rest: HashMap<Site, Vec<Slot>>,
    pub(super) cells: BTreeMap<(Site, Atom), Slot>,
    rounds: crate::dataflow::Widening<(Site, Atom)>,
    pub(super) links: HashMap<Site, Slot>,
    descriptors: crate::bitset::BitSet,
    pub(super) modified: crate::bitset::BitSet,
    initial: HashMap<(Site, Atom), Initial>,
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
    pub(super) callbacks: crate::bitset::BitSet,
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

/// A definition creates an own cell unconditionally. An assignment
/// during construction still depends on the inherited property chain.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Initial {
    Defined,
    Assigned,
}

impl Objects {
    pub(super) fn definite(&self, site: Site, atom: Atom) -> bool {
        self.initial.get(&(site, atom)) == Some(&Initial::Defined)
    }

    pub(super) fn defines(&self, atom: Atom) -> bool {
        self.initial.iter().any(|(&(_, key), &kind)| key == atom && kind == Initial::Defined)
    }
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

    pub(super) fn typed_keys(&self) -> bool {
        self.objects.key_rule == crate::bytecode::KeyRule::TypedValue
    }

    /// A typed boolean has no descriptor cell, so it cannot complete a
    /// table access or expose a stored value to a hook. Narrow only the
    /// normal edge. The field effect keeps the original, possibly throwing
    /// receiver. Strings and numbers can have primitive descriptors.
    pub(super) fn record_access(&self, base: Slot) -> bool {
        records(self, self.normal_access(base, ValueType::Boolean))
    }

    /// Refine only the value reaching a table cell. Bounds and effects
    /// must continue to use the original operand, including errors.
    pub(super) fn normal_access(&self, mut slot: Slot, rejected: ValueType) -> Slot {
        if self.typed_keys() {
            slot.ty = slot.ty.meet(Type::language(rejected).complement_languages());
        }
        slot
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
        if self.escaped() || !self.record_access(base) {
            return Slot::ANY;
        }
        let mut seen = Vec::new();
        let sites = self.sites(base.value).to_vec();
        // A named property can also be reached by an indexed store. Read
        // both cells so later growth wakes this reader even through aliases.
        let indexed = if self.aliases_elements(atom) { self.element_of(base) } else { Slot::UNSET };
        sites.into_iter().fold(indexed, |read, site| {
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
        if self.objects.definite(site, atom)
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
        let mut read = Slot::UNSET;
        for index in 0..self.sites(base.value).len() {
            let site = self.sites(base.value)[index];
            let own = self.own(site, ELEMENTS);
            read = read.join(self, own);
        }
        read
    }

    /// Bounds and sealed storage use the same guest key for physical slot zero.
    pub(super) fn element_origin(&self, site: Site) -> super::encodings::Origin {
        use super::encodings::Origin;
        match self.allocation(site) {
            Allocation::Array { one_based: true, .. } | Allocation::ArrayOf { one_based: true, .. } => Origin::One,
            _ => Origin::Zero,
        }
    }

    /// A key is present only if every possible receiver covers its entire range.
    /// Receivers can have different origins even when their lengths agree.
    #[cfg_attr(not(stencil_build), cold, inline(never))]
    pub(super) fn within_elements(&mut self, base: Slot, key: Slot) -> bool {
        let Some(range) = key.integer_range() else {
            return false;
        };
        if !records(self, base) || self.escaped() {
            return false;
        }
        (0..self.sites(base.value).len()).all(|index| {
            let site = self.sites(base.value)[index];
            // Stores also consume the bounds proof without reading a cell.
            self.watch(Location::Structure(site));
            let first = self.element_origin(site).base() as i64;
            self.dense_at(site).is_some_and(|length| {
                range.min >= first && range.max < first + i64::from(length)
            })
        })
    }

    /// The fewest elements every record of `site` holds, all present: `None` where code may have left a hole in or
    /// shrunk its records, or code the solve does not see holds them.
    pub fn dense_at(&self, site: Site) -> Option<u32> {
        let kept = !self.objects.holey.contains(&site) && !self.objects.released.contains(site as usize);
        kept.then(|| self.objects.lengths.get(&site).copied()).flatten()
    }

    /// Records that the records of `site` hold at least `length` elements from their making on, none a hole.
    pub(super) fn made_dense(&mut self, record: Slot, length: u32) {
        for index in 0..self.sites(record.value).len() {
            let site = self.sites(record.value)[index];
            let least = self.objects.lengths.get(&site).map_or(length, |&known| known.min(length));
            self.objects.lengths.insert(site, least);
        }
    }

    /// Records that code may have left holes in, or shrunk, the records `base` may be.
    pub(super) fn holed(&mut self, base: Slot) {
        for index in 0..self.sites(base.value).len() {
            let site = self.sites(base.value)[index];
            if self.objects.lengths.contains_key(&site) && !self.objects.holey.contains(&site) {
                self.objects.holey.push(site);
                self.changed(Location::Object(site));
            }
        }
    }

    /// The receiver construction `at` (function, pc) makes for the closures `callee` names: a
    /// record of the construction's site, linked to what each closure's `prototype` reads.
    #[cold]
    pub fn constructed(&mut self, at: (u32, u32), callee: Slot) -> Slot {
        let site = self.site_at(Position::Construction(at.0, at.1), Allocation::Empty);
        let link = self.named_load(callee, self.objects.prototype);
        self.inherit_link(site, link);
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
        let mut empty = self.typed_keys();
        for (index, value) in values.enumerate() {
            let atom = self.objects.literals[shape][index];
            empty &= value.ty == Type::language(ValueType::Undefined);
            self.define(record, atom, value);
        }
        empty
    }
}
