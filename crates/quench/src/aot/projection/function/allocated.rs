//! The typed allocation handles of the lowering. A site's placement proof (`Placed`) decides which handle its record takes:
//! `Allocated<Static>` (image data, pinned as a root by its `StaticProof`), `Allocated<Region>` (the activation's stack
//! slot), or `Allocated<Heap>` (the collector's arena, the one allocation edge). A `Register` record makes no allocation:
//! its fields are variables, so it is `Emitted::Register`. Each handle's only makers are `Definer::record` and the
//! private constructor here, so the lifetime a value carries is the one its proof proved.
//!
//! A store into a home is typed by the home's lifetime `Dest<D>`: `Definer::store` takes a value of lifetime `V` only
//! where `V: Holds<D>` (`quench_runtime::staged::lifetime`), so a region record cannot be stored into a heap or static
//! home, which the lowering does not even construct.
use super::super::module::{Edge, data_address};
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::Rep;
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::Register;
use quench_runtime::staged::abstract_frame::Snapshot;
use quench_runtime::staged::lifetime::{self, Heap, Holds, Lifetime, Placed, Region, Static};
use std::marker::PhantomData;

/// A record the lowering emitted at lifetime `L`, as the word its site's records are addressed by.
#[derive(Clone, Copy)]
pub(super) struct Allocated<L: Lifetime> {
    word: ir::Value,
    lifetime: PhantomData<L>,
}

impl<L: Lifetime> Allocated<L> {
    fn new(word: ir::Value) -> Self {
        Self { word, lifetime: PhantomData }
    }

    fn word(self) -> ir::Value {
        self.word
    }
}

/// The record a `Placed` proof emitted: one variant per lifetime. `Register` makes no allocation, so its word is a
/// constant no row reads.
#[derive(Clone, Copy)]
pub(super) enum Emitted {
    Static(Allocated<Static>),
    Region(Allocated<Region>),
    Heap(Allocated<Heap>),
    Register(ir::Value),
}

impl Emitted {
    /// The word the record is addressed by. This is the one place the lifetime is erased: the closed rows and the call
    /// arguments take words (`ClosedPlans::allocated`, `Definer::pass`).
    pub(super) fn word(self) -> ir::Value {
        match self {
            Self::Static(record) => record.word(),
            Self::Region(record) => record.word(),
            Self::Heap(record) => record.word(),
            Self::Register(word) => word,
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
        let bytes = self.module.storage.bytes(site);
        let emitted = match proof {
            Placed::Register(_) => return Emitted::Register(self.declare_fields(site)),
            Placed::Static(proof) => {
                let data = self.module.static_record(proof, bytes);
                Emitted::Static(Allocated::new(data_address(self.builder, data)))
            }
            Placed::Region(_) => {
                Emitted::Region(Allocated::new(code::record_slot(self.builder, types::I64, bytes as u32)))
            }
            Placed::Heap(_) => {
                let size = code::constant(self.builder, types::I64, bytes as i64);
                Emitted::Heap(Allocated::new(self.edge(Edge::Allocate, &[size])[0]))
            }
        };
        self.module.storage.initialize(self.builder, site, emitted.word());
        emitted
    }

    /// Stores `value` into `dest`, a home of lifetime `D`. The bound `V: Holds<D>` is the rule: a value may be held only
    /// by a home that does not outlive it.
    fn store<V, D>(&mut self, dest: Dest<D>, value: Allocated<V>, before: &Snapshot) -> Result<(), Missing>
    where
        V: Holds<D>,
        D: Lifetime,
    {
        self.write(dest.register, value.word(), Rep::Word, before)
    }

    /// Binds the record `value` a row defines to `register`: a typed store into the register's home.
    pub(super) fn bind(&mut self, register: Register, value: Emitted, before: &Snapshot) -> Result<(), Missing> {
        let home = Dest::<lifetime::Register>::register(register);
        match value {
            Emitted::Static(record) => self.store(home, record, before),
            Emitted::Region(record) => self.store(home, record, before),
            Emitted::Heap(record) => self.store(home, record, before),
            Emitted::Register(word) => self.write(register, word, Rep::Word, before),
        }
    }
}
