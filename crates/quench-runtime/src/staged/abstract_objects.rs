//! The abstract VM's objects: each allocation site's named properties as cells of the program's
//! store, each site's prototype link, and the prototype object a closure site's functions carry.
//! These are the VM's named read, store and definition run on sites instead of records
//! (field-sensitive inclusion points-to: Smaragdakis and Balatsouras, "Pointer Analysis", 2015).
//! A read joins the own cell with what the link reads, to the end of the chain: `undefined` there,
//! except an atom the realm's prototype at that end holds, which reads any value.

use super::abstract_frame::{AbstractFrame, Slot, constant_word};
use super::abstract_stage::{Abstract, AbstractValue, Site};
use super::{Allocation, Constant, Frame, NamedStore};
use crate::bytecode::{FieldBase, FieldLookup, Register};
use crate::typed_ir::Type;
use crate::{ResidualProgram, Value, ValueType};
use std::collections::HashMap;

/// Where a site's records come from: an instruction's allocation, a construction's receiver, or
/// the prototype object the functions of a closure site carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Position {
    Allocation(u32, u32),
    Construction(u32, u32),
    Prototype(Site),
}

/// The atoms `Object.prototype` and `Function.prototype` hold: a read that reaches the end of a
/// plain object's or a function's chain at one of them reads any value.
const INHERITED: [&str; 17] = [
    "constructor", "hasOwnProperty", "isPrototypeOf", "propertyIsEnumerable", "toString",
    "toLocaleString", "valueOf", "__proto__", "__defineGetter__", "__defineSetter__",
    "__lookupGetter__", "__lookupSetter__", "call", "apply", "bind", "name", "length",
];

/// The cell key of every element of an array site's records: no atom names it, since the atom
/// table is indexed below its length.
pub const ELEMENTS: u32 = u32::MAX;

/// The program's objects as the solve knows them.
#[derive(Default)]
pub struct Objects {
    cells: HashMap<(Site, u32), Slot>,
    rounds: HashMap<(Site, u32), u8>,
    links: HashMap<Site, Slot>,
    /// The atoms every record of a site holds as its own from its making on (a literal's shape,
    /// its definitions): a read of one is its own cell's alone.
    definite: Vec<(Site, u32)>,
    /// The sites whose records code the solve does not see may hold (`Abstract::release`): their
    /// cells read any value.
    released: Vec<Site>,
    /// The functions of released closures, which code the solve does not see may call with any
    /// arguments, not yet entered (`Abstract::take_released`).
    entries: Vec<u32>,
    /// Each literal site's atoms, in the order its registers hold their values.
    literals: Vec<Vec<u32>>,
    prototype: Option<u32>,
    length: Option<u32>,
    inherited: Vec<u32>,
}

impl Objects {
    /// The objects of `program`, none stored yet.
    #[cold]
    pub fn of(program: &ResidualProgram) -> Self {
        let atom = |name: &str| program.atoms.iter().position(|text| text == name).map(|at| at as u32);
        Self {
            literals: (&program.object_sites).into_iter().map(|site| site.atoms.to_vec()).collect(),
            prototype: atom("prototype"),
            length: atom("length"),
            inherited: INHERITED.iter().filter_map(|name| atom(name)).collect(),
            ..Self::default()
        }
    }
}

/// How a site's chain ends: at `Object.prototype`, at `Function.prototype`, or at a realm
/// prototype the solve does not model (an array's, a regexp's), whose every atom reads any value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Object,
    Function,
    Opaque,
}

fn end_of(allocation: Allocation, position: Position) -> End {
    match (allocation, position) {
        (_, Position::Construction(..) | Position::Prototype(_)) => End::Object,
        (Allocation::Empty | Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. }, _) => End::Object,
        (Allocation::Closure { .. }, _) => End::Function,
        _ => End::Opaque,
    }
}

fn undefined() -> Slot {
    let (value, ty) = constant_word(Constant::untyped(Value::UNDEFINED));
    Slot { value, ty }
}

/// Whether every value `slot` holds is a record of a site it names, or `null` or `undefined`,
/// whose named access raises, so the access goes on only on a record.
fn records(stage: &Abstract, slot: Slot) -> bool {
    let objects = Type::language(ValueType::Object).join(Type::language(ValueType::Function));
    slot.ty.is_subtype(objects.join(Type::NULLISH)) && !stage.sites(slot.value).is_empty()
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
    pub fn named_load(&mut self, base: Slot, atom: u32) -> Slot {
        if base.ty == Type::NEVER {
            return Slot::UNSET;
        }
        if self.escaped() || !records(self, base) {
            return Slot::ANY;
        }
        let mut seen = Vec::new();
        let sites = self.sites(base.value).to_vec();
        sites.into_iter().fold(Slot::UNSET, |read, site| {
            let one = self.site_load(site, atom, &mut seen);
            read.join(self, one)
        })
    }

    /// The read of `atom` from the records of `site`: its own cell, then what its link reads.
    #[cold]
    fn site_load(&mut self, site: Site, atom: u32, seen: &mut Vec<Site>) -> Slot {
        if seen.contains(&site) {
            return Slot::UNSET;
        }
        seen.push(site);
        if self.objects.released.contains(&site) {
            return Slot::ANY;
        }
        let (position, allocation) = self.sites[site as usize];
        let own = self.objects.cells.get(&(site, atom)).copied().unwrap_or(Slot::UNSET);
        if self.objects.definite.contains(&(site, atom)) {
            return own;
        }
        let inherited = match self.objects.links.get(&site).copied() {
            Some(link) if records(self, link) => {
                let links = self.sites(link.value).to_vec();
                links.into_iter().fold(Slot::UNSET, |read, at| {
                    let one = self.site_load(at, atom, seen);
                    read.join(self, one)
                })
            }
            Some(_) => Slot::ANY,
            None => self.chain_end(site, (position, allocation), atom),
        };
        own.join(self, inherited)
    }

    /// What a read of `atom` finds at the end of `site`'s chain.
    fn chain_end(&mut self, site: Site, (position, allocation): (Position, Allocation), atom: u32) -> Slot {
        let objects = &self.objects;
        match end_of(allocation, position) {
            End::Function if Some(atom) == objects.prototype => {
                let prototype = self.site_at(Position::Prototype(site), Allocation::Empty);
                let value = self.record_of(prototype, super::abstract_word::AbstractWord::TOP);
                Slot { value, ty: Type::language(ValueType::Object) }
            }
            End::Opaque if Some(atom) == objects.length => Slot { ty: Type::NUMBER, ..Slot::ANY },
            End::Opaque => Slot::ANY,
            _ if objects.inherited.contains(&atom) => Slot::ANY,
            _ => undefined(),
        }
    }

    /// The VM's named store or definition of `value` as `atom` of `base`: joined into each site's
    /// cell (a weak update: one cell for every record of the site). A store to a record of no
    /// known site, or of a released one, releases the value.
    #[cold]
    pub fn named_store(&mut self, base: Slot, atom: u32, value: Slot) {
        if !records(self, base) {
            self.release([value]);
            return;
        }
        let sites = self.sites(base.value).to_vec();
        for site in sites {
            self.grow((site, atom), value);
            if self.objects.released.contains(&site) {
                self.release([value]);
            }
        }
    }

    /// A definition of `atom` on a record being made, which every record of its sites then holds.
    #[cold]
    pub fn define(&mut self, record: Slot, atom: u32, value: Slot) {
        for site in self.sites(record.value).to_vec() {
            if !self.objects.definite.contains(&(site, atom)) {
                self.objects.definite.push((site, atom));
            }
        }
        self.named_store(record, atom, value);
    }

    /// Hands `values` to code the solve does not see (a call it cannot resolve, a row it cannot
    /// run): every site they reach, through cells and links, is released, and each released
    /// closure's function is queued to be entered with any arguments. An unknown word then names
    /// only released records, so reading any value through it stays sound.
    #[cold]
    pub fn release(&mut self, values: impl IntoIterator<Item = Slot>) {
        let mut work: Vec<Site> = values.into_iter().flat_map(|slot| self.sites(slot.value).to_vec()).collect();
        while let Some(site) = work.pop() {
            if self.objects.released.contains(&site) {
                continue;
            }
            self.objects.released.push(site);
            self.mark_grown();
            if let Allocation::Closure { function } = self.sites[site as usize].1 {
                self.objects.entries.push(function);
            }
            let held: Vec<Slot> = self.objects.cells.iter().filter(|((at, _), _)| *at == site).map(|(_, slot)| *slot)
                .chain(self.objects.links.get(&site).copied())
                .collect();
            for slot in held {
                work.extend_from_slice(self.sites(slot.value));
            }
        }
    }

    /// The functions released closures may be called as since the last ask.
    pub fn take_released(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.objects.entries)
    }

    /// Joins `value` into the cell `key`: the program's store, so a growth re-runs its readers.
    fn grow(&mut self, key: (Site, u32), value: Slot) {
        let old = self.objects.cells.get(&key).copied().unwrap_or(Slot::UNSET);
        let mut new = old.join(self, value);
        if new == old {
            return;
        }
        let rounds = self.objects.rounds.entry(key).or_default();
        *rounds += 1;
        if *rounds > crate::typed_ir::WIDENING_ROUNDS {
            new = Slot::ANY;
        }
        self.objects.cells.insert(key, new);
        self.mark_grown();
    }

    /// The receiver construction `at` (function, pc) makes for the closures `callee` names: a
    /// record of the construction's site, linked to what each closure's `prototype` reads.
    #[cold]
    pub fn constructed(&mut self, at: (u32, u32), callee: Slot) -> Slot {
        let site = self.site_at(Position::Construction(at.0, at.1), Allocation::Empty);
        let link = match self.objects.prototype {
            Some(atom) => self.named_load(callee, atom),
            None => Slot::ANY,
        };
        let old = self.objects.links.get(&site).copied().unwrap_or(Slot::UNSET);
        let new = old.join(self, link);
        if new != old {
            self.objects.links.insert(site, new);
            self.mark_grown();
        }
        let value = self.record_of(site, super::abstract_word::AbstractWord::TOP);
        Slot { value, ty: Type::language(ValueType::Object) }
    }

    /// A literal of `site`'s shape holding `values`: each its atom's cell.
    #[cold]
    pub(super) fn literal(&mut self, record: Slot, site: u32, values: &[Slot]) {
        let atoms = self.objects.literals.get(site as usize).cloned().unwrap_or_default();
        if atoms.len() != values.len() {
            self.release(values.iter().copied());
            return;
        }
        for (atom, value) in atoms.into_iter().zip(values) {
            self.define(record, atom, *value);
        }
    }
}

impl AbstractFrame {
    /// The base a named read's lookup reads from: a register, or `this`.
    fn base(&self, base: FieldBase) -> Slot {
        match base.register_index() {
            Some(register) => self.slot(register),
            None if base == FieldBase::THIS => self.this,
            None => Slot::ANY,
        }
    }

    /// The objects an allocation writes at once: a literal's registers as its atoms' cells.
    #[cold]
    pub(super) fn fill(&self, stage: &mut Abstract, record: Slot, allocation: Allocation) {
        match allocation {
            Allocation::ObjectPair { site, first, second } => {
                stage.literal(record, site, &[self.slot(first), self.slot(second)]);
            }
            Allocation::ObjectLiteral { site, window } => {
                let values: Vec<Slot> = (0..window.count).map(|at| self.slot(window.base + at)).collect();
                stage.literal(record, site, &values);
            }
            Allocation::ArrayOf { elements, .. } => {
                for register in elements.registers() {
                    stage.named_store(record, ELEMENTS, self.slot(*register));
                }
            }
            Allocation::ConstArray { .. } | Allocation::Template { .. } => {
                stage.named_store(record, ELEMENTS, Slot::ANY);
            }
            _ => {}
        }
    }
}

/// A row its plan leaves takes the abstract VM's read and store in place; an element access is
/// the access of an array site's elements cell, a read past them `undefined`.
impl super::ElementFrame<Abstract> for AbstractFrame {
    fn general_stores(&self) -> bool {
        true
    }
    fn general_loads(&self) -> bool {
        true
    }
    fn element_load(
        &mut self,
        stage: &mut Abstract,
        [base, _key]: [crate::bytecode::Operand; 2],
        _destination: Register,
    ) -> Option<(AbstractValue, Type)> {
        let base = self.operand_slot(base).unwrap_or(Slot::ANY);
        let read = stage.named_load(base, ELEMENTS).join(stage, undefined());
        Some((read.value, read.ty))
    }
    fn element_store(&mut self, stage: &mut Abstract, store: super::KeyedStore) -> Option<AbstractValue> {
        stage.named_store(self.slot(store.object), ELEMENTS, self.slot(store.value));
        Some(AbstractValue::TOP)
    }
}

impl super::NumericFrame<Abstract> for AbstractFrame {
    fn field_load(
        &mut self,
        stage: &mut Abstract,
        lookup: FieldLookup,
        _destination: Register,
    ) -> Option<(AbstractValue, Type)> {
        let read = match lookup {
            FieldLookup::Atom { atom, base, .. } => stage.named_load(self.base(base), atom),
            FieldLookup::Site(_) => Slot::ANY,
        };
        Some((read.value, read.ty))
    }

    fn field_store(&mut self, stage: &mut Abstract, store: NamedStore) -> Option<AbstractValue> {
        let base = store.object.map_or(self.this, |object| self.slot(object));
        stage.named_store(base, store.atom, self.slot(store.value));
        Some(AbstractValue::TOP)
    }
}

/// An allocation is a record of its site (`Abstract::allocate`); a closure is a function, a
/// concatenation a string, any other literal an object.
impl super::AllocationFrame<Abstract> for AbstractFrame {
    fn allocate_value(
        &mut self,
        stage: &mut Abstract,
        destination: Register,
        allocation: super::Allocation,
        _proof: (),
    ) -> Option<AbstractValue> {
        let value = stage.allocate(self.at, allocation);
        let ty = match allocation {
            Allocation::Closure { .. } => Type::language(ValueType::Function),
            Allocation::Concat { .. } => Type::language(ValueType::String),
            _ => Type::language(ValueType::Object),
        };
        self.fill(stage, Slot { value, ty }, allocation);
        self.write(stage, destination, value, ty);
        Some(value)
    }

    /// An element definition stores the value whose register the row read last (`Frame::tagged`).
    fn define_element(
        &mut self,
        stage: &mut Abstract,
        array: AbstractValue,
        _index: u32,
        value: AbstractValue,
    ) -> Option<()> {
        let value = self.tagged.filter(|slot| slot.value == value).unwrap_or(Slot { value, ..Slot::ANY });
        let array = Slot { value: array, ty: Type::language(ValueType::Object) };
        stage.named_store(array, ELEMENTS, value);
        Some(())
    }
}
