//! The typed allocation handles of the lowering. A site's placement proof (`Placed`) decides which handle its record takes:
//! `Allocated<Static>` (image data, pinned as a root by its `StaticProof`), `Allocated<Region>` (the activation's stack
//! slot), or `Allocated<Heap>` (the collector's arena, the one allocation edge). A `Register` record makes no allocation:
//! its fields are variables, so it is `Emitted::Register`. Each handle's only makers are `Definer::record` and the
//! private constructor here, so the lifetime a value carries is the one its proof proved.
//!
//! A handle leaves the lowering as an `AllocatedRecord` (its word with its `HeldLifetime`), so the closed rows and the call
//! arguments take the lifetime with the word. A store into a home is typed by the home's lifetime `Dest<D>`:
//! `Definer::store` takes a value of lifetime `V` only where `V: Holds<D>` (`quench_runtime::staged::lifetime`), so a
//! region record cannot be stored into a heap or static home, which the lowering does not even construct.
use super::super::module::{Edge, data_address};
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::{Rep, AllocatedRecord};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::lifetime::{
    self, Heap, HeldLifetime, Holds, Lifetime, Placed, Placement, Region, Static, StoredProof, StoredValue,
};
use quench_runtime::staged::proofs::{RowFacts, Site};
use quench_runtime::staged::sealed::Place;
use std::marker::PhantomData;

/// A record the lowering emitted at lifetime `L`: the word its site's records are addressed by, and the lifetime the
/// placement proof gave it as data (`HeldLifetime`).
#[derive(Clone, Copy)]
pub(super) struct Allocated<L: Lifetime> {
    word: ir::Value,
    held: HeldLifetime,
    lifetime: PhantomData<L>,
}

impl<L: Lifetime> Allocated<L> {
    fn new(word: ir::Value, held: HeldLifetime) -> Self {
        Self { word, held, lifetime: PhantomData }
    }

    fn word(self) -> ir::Value {
        self.word
    }

    fn record(self) -> AllocatedRecord {
        AllocatedRecord::new(self.word, self.held)
    }
}

/// The record a `Placed` proof emitted: one variant per lifetime. `Register` makes no allocation, so its word is a
/// constant no row reads.
#[derive(Clone, Copy)]
pub(super) enum Emitted {
    Static(Allocated<Static>),
    Region(Allocated<Region>),
    Heap(Allocated<Heap>),
    Register(Allocated<lifetime::Register>),
}

impl Emitted {
    /// The record as the closed rows and the calls take it: its word with the lifetime its proof gave it.
    pub(super) fn record(self) -> AllocatedRecord {
        match self {
            Self::Static(record) => record.record(),
            Self::Region(record) => record.record(),
            Self::Heap(record) => record.record(),
            Self::Register(record) => record.record(),
        }
    }
}

/// A home a record's value is stored into, typed by its lifetime `D`. The lowering makes only the activation's register
/// homes (`Dest<lifetime::Register>`); a field of a heap or static object is stored by a row that takes a register word.
#[derive(Clone, Copy)]
pub(super) struct Dest<D: Lifetime> {
    register: Register,
    lifetime: PhantomData<D>,
}

impl Dest<lifetime::Register> {
    /// The home of `register`: the activation's variable for it.
    pub(super) fn register(register: Register) -> Self {
        Self { register, lifetime: PhantomData }
    }
}

impl Definer<'_, '_, '_> {
    /// The record `proof` makes: its allocation at the proof's lifetime, or for `Register` its fields' variables
    /// (`declare_fields`). The allocated word initializes the site's words, once.
    pub(super) fn record(&mut self, proof: Placed) -> Emitted {
        let site = proof.site();
        let held = HeldLifetime::of(&proof);
        let bytes = self.module.storage.bytes(site);
        let emitted = match proof {
            Placed::Register(_) => {
                return Emitted::Register(Allocated::new(self.declare_fields(site), held));
            }
            Placed::Static(proof) => {
                let data = self.module.static_record(proof, bytes);
                Emitted::Static(Allocated::new(data_address(self.builder, data), held))
            }
            Placed::Region(_) => {
                let slot = code::record_slot(self.builder, types::I64, bytes as u32);
                Emitted::Region(Allocated::new(slot, held))
            }
            Placed::Heap(_) => {
                let size = code::constant(self.builder, types::I64, bytes as i64);
                Emitted::Heap(Allocated::new(self.edge(Edge::Allocate, &[size])[0], held))
            }
        };
        self.module.storage.initialize(self.builder, site, emitted.record().word());
        emitted
    }

    /// The record a construction the solve proves makes at `site` (`Target::Allocated`). An Error record holds the call's
    /// message, its first argument (or the empty string, where the call passed none), at the place the storage gives it;
    /// an array keeps its elements (`allocate_array`).
    pub(super) fn allocate_made(
        &mut self,
        site: Site,
        mut arguments: impl Iterator<Item = Register>,
        before: &RowFacts,
    ) -> Result<Emitted, Missing> {
        if self.module.storage.error_class(site).is_none() {
            return self.allocate_array(site).map_err(Missing::Storage);
        }
        // A construction with no message, or with `undefined` as its constant message, holds the empty string.
        let message = arguments.next().filter(|&register| !self.undefined_message(register));
        if let Some(register) = message {
            // The message is held by the record, so it must outlive the activation the record is built in.
            self.returnable_at(register)?;
        }
        let no_place = || Missing::Storage("an Error record with no message place".into());
        let place: Place = self.module.storage.error_message(site).ok_or_else(no_place)?;
        let proof = self.proof_of(site);
        // A record kept in registers has no memory for its message word, so its message cannot be stored.
        if proof.placement() == Placement::Register {
            return Err(Missing::Storage("an Error record kept in registers".into()));
        }
        let stored = self.message_proof(message, site)?;
        let emitted = self.record(proof);
        let word = self.message_word(message, before)?;
        code::field_write(self.builder, emitted.record().word(), place, StoredValue::with(word, stored));
        Ok(emitted)
    }

    /// The proof that the message an Error record `site` holds may be stored in it (`Proofs::store_into`): the empty
    /// string, a static word no allocation backs, where the construction gave none.
    pub(super) fn message_proof(&self, message: Option<Register>, site: Site) -> Result<StoredProof, Missing> {
        let Some(register) = message else {
            return Ok(StoredProof::Scalar);
        };
        self.proven(|proofs| proofs.store_into(self.index, self.row, register, &[site]))
            .ok_or_else(|| Missing::StoreHome { name: "message".to_owned() })
    }

    /// Whether register `register` holds `undefined` as a constant: the message a construction with none is given, which
    /// the record holds as the empty string (`held_undefined`, the solve's criterion too).
    pub(super) fn undefined_message(&self, register: Register) -> bool {
        self.proven(|proofs| proofs.held_undefined(self.index, self.row, register))
    }

    /// The word an Error record's message word holds: the message register's value, or the empty string where the
    /// construction passed none (`message` is `None`).
    pub(super) fn message_word(&mut self, message: Option<Register>, before: &RowFacts) -> Result<ir::Value, Missing> {
        match message {
            Some(register) => self.operand(Operand::register(register), Rep::Word, before),
            None => self.empty_word(),
        }
    }

    /// The word of the empty string: the address of its static data, which the closed program declares once.
    fn empty_word(&mut self) -> Result<ir::Value, Missing> {
        let text = self.module.set.empty_text();
        let data = self
            .module
            .string_data(text)
            .ok_or_else(|| Missing::Storage("the empty string has no data".into()))?;
        Ok(data_address(self.builder, data))
    }

    /// Stores `value` into `dest`, a home of lifetime `D`. The bound `V: Holds<D>` is the rule: a value may be held only
    /// by a home that does not outlive it.
    fn store<V, D>(&mut self, dest: Dest<D>, value: Allocated<V>, before: &RowFacts) -> Result<(), Missing>
    where
        V: Holds<D>,
        D: Lifetime,
    {
        self.write(dest.register, value.word(), Rep::Word, before)
    }

    /// Binds the record `value` a row defines to `register`: a typed store into the register's home.
    pub(super) fn bind(&mut self, register: Register, value: Emitted, before: &RowFacts) -> Result<(), Missing> {
        let home = Dest::<lifetime::Register>::register(register);
        match value {
            Emitted::Static(record) => self.store(home, record, before),
            Emitted::Region(record) => self.store(home, record, before),
            Emitted::Heap(record) => self.store(home, record, before),
            Emitted::Register(record) => self.write(register, record.word(), Rep::Word, before),
        }
    }
}
