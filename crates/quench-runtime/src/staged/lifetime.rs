//! The lifetime of each allocation the closed world makes, proven from the solve's facts alone. A record is `Static`
//! where its site is made in the module body's prefix, so once per program run, and no code the solve does not see
//! holds it. It is `Region` where it is made at most once per activation and no value it reaches outlives that
//! activation. It is `Register` where it is `Region` and, further, every use of it is a field access by a known atom
//! or a copy between registers (`register::fields_only`): then no memory holds it at all, and each field is a
//! variable. Every other record is `Heap`, the GC arena's. `AllocationPlan` is built only by `plans`, so a backend
//! allocates each site through its proof.
//!
//! A region record's fields may hold references: the collector's stack scan is conservative (`mark_stack` reads every
//! word from its own frame up to the residual entry's), so a word in a region's stack slot marks the object it names
//! (`quench/src/aot/replay_support/collector.rs`, `Heap::mark_stack`), as it marks a value spilled to a register.

mod register;

use super::Allocation;
use super::abstract_flow::Solved;
use super::abstract_objects::Position;
use super::abstract_stage::{Abstract, AbstractValue, Site};
use crate::bytecode::ResidualProgram;
use register::{fields_only, is_object};
use std::collections::HashMap;

/// Where a record lives: in static data, in its activation's stack frame, or in the GC arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifetime {
    /// A `Region` record every use of which is a field access by a known atom, or a copy between registers: its
    /// fields are variables of the activation, and the record needs no memory.
    Register,
    /// Made at most once per activation of its function, and no value it reaches outlives that activation.
    Region,
    /// Made exactly once per program run, in the module body before its first backward target.
    Static,
    /// Anything else: the arena, which the collector traces.
    Heap,
}

/// Where a record's words are placed. A backend dispatches on this, never on `Lifetime` itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// The image's writable data, declared once per site and zeroed, scanned by the collector as image records.
    ///
    /// Interpreter hook: the interpreter has no `StaticData` placement, and its allocation entries (`Heap::alloc_object`,
    /// `Heap::alloc_object_from_header`) take no allocation site. The data half is `SiteLifetimes`, keyed by function
    /// and pc. No runtime reads it yet, so every interpreter record takes `Placement::Collector`.
    StaticData,
    /// The activation's stack frame: freed when the function returns, with no collector work.
    ActivationFrame,
    /// No memory: each field of the record is a variable of the activation (`Lifetime::Register`).
    Register,
    /// The collector's arena.
    Collector,
}

impl Lifetime {
    /// The placement a record of this lifetime takes. The sole mapping: every backend's allocation of a site reads it.
    pub const fn placement(self) -> Placement {
        match self {
            Self::Static => Placement::StaticData,
            Self::Region => Placement::ActivationFrame,
            Self::Register => Placement::Register,
            Self::Heap => Placement::Collector,
        }
    }
}

/// A site's proven lifetime, with the function and pc of the instruction that makes it. Its fields are private to this
/// module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllocationPlan {
    owner: Option<u32>,
    pc: Option<u32>,
    lifetime: Lifetime,
}

impl AllocationPlan {
    /// The function whose instruction makes the record; `None` for a construction's receiver or a host's object.
    pub fn owner(&self) -> Option<u32> {
        self.owner
    }

    /// The pc of the instruction that makes the record, in its `owner`; `None` where no instruction makes it.
    pub fn pc(&self) -> Option<u32> {
        self.pc
    }

    pub fn lifetime(&self) -> Lifetime {
        self.lifetime
    }
}

/// The plan of every site the solve names, indexed by site. `placed(site, atom)` is whether the storage gives the
/// field `atom` of `site`'s records a place, the one representation a `Register` field needs.
pub fn plans(
    program: &ResidualProgram,
    stage: &Abstract,
    solved: &[Option<Solved>],
    placed: &dyn Fn(Site, u32) -> bool,
) -> Vec<AllocationPlan> {
    (0..stage.sites.len())
        .map(|index| {
            let (position, _) = stage.sites[index];
            let (owner, pc) = match position {
                Position::Allocation(owner, pc) => (Some(owner), Some(pc)),
                _ => (None, None),
            };
            let lifetime = lifetime(stage, solved, (program, placed), index as Site);
            AllocationPlan { owner, pc, lifetime }
        })
        .collect()
}

/// The proven lifetime of each site an instruction makes, keyed by the function and pc of that instruction: the
/// per-site table an allocation entry reads by where it runs (`Placement::StaticData`). Built only from `plans`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SiteLifetimes {
    lifetimes: HashMap<(u32, u32), Lifetime>,
}

impl SiteLifetimes {
    /// The table of `plans`. A site no instruction makes (a construction's receiver, a host's object) has no key.
    pub fn new(plans: &[AllocationPlan]) -> Self {
        let lifetimes = plans
            .iter()
            .filter_map(|plan| Some(((plan.owner?, plan.pc?), plan.lifetime)))
            .collect();
        Self { lifetimes }
    }

    /// The lifetime of the record the instruction at `pc` of function `owner` makes; `None` where no site is made there.
    pub fn lookup(&self, owner: u32, pc: u32) -> Option<Lifetime> {
        self.lifetimes.get(&(owner, pc)).copied()
    }
}

/// The first rule `site`'s records satisfy, in the order `Static`, `Register`, `Region`, else `Heap`. `Register`
/// needs every `Region` condition, and the proof of `register::fields_only`.
fn lifetime(
    stage: &Abstract,
    solved: &[Option<Solved>],
    (program, placed): (&ResidualProgram, &dyn Fn(Site, u32) -> bool),
    site: Site,
) -> Lifetime {
    let (position, allocation) = stage.sites[site as usize];
    let Position::Allocation(owner, pc) = position else {
        return Lifetime::Heap;
    };
    if !makes_record(allocation) || stage.objects.released.contains(site as usize) {
        Lifetime::Heap
    } else if stage.entry_edge((owner, pc)).is_some() {
        Lifetime::Static
    } else if stage.allocated_per_activation(owner, pc)
        && !tracked_words(stage, site)
        && !escapes(stage, solved, site)
    {
        if is_object(allocation) && fields_only(program, stage, solved, site, placed) {
            Lifetime::Register
        } else {
            Lifetime::Region
        }
    } else {
        Lifetime::Heap
    }
}

/// Whether `allocation` makes an object or an array: a record whose fields the backend lays out as words.
fn makes_record(allocation: Allocation) -> bool {
    matches!(
        allocation,
        Allocation::Empty
            | Allocation::Array { .. }
            | Allocation::ArrayOf { .. }
            | Allocation::ObjectPair { .. }
            | Allocation::ObjectLiteral { .. }
    )
}

/// Whether the solve keeps a prototype link or an abstract store cell for `site`'s records. Such a record keeps words
/// in the solve's own tables that the lifetime rules do not model, so it stays `Heap`.
fn tracked_words(stage: &Abstract, site: Site) -> bool {
    stage.objects.links.contains_key(&site) || stage.stores_to(site)
}

/// Whether a value `site`'s records may be reached through once their activation returns: a returned value, a cell
/// or link of the program, a binding (a captured or environment slot), or an abstract store cell.
fn escapes(stage: &Abstract, solved: &[Option<Solved>], site: Site) -> bool {
    let names = |value: AbstractValue| stage.reachable_sites(value).contains(&site);
    solved.iter().flatten().any(|body| names(body.returned.value))
        || stage.objects.cells.values().any(|slot| names(slot.value))
        || stage.objects.links.values().any(|slot| names(slot.value))
        || stage.bindings().bound_slots().any(|slot| names(slot.value))
        || stage.stored_values().any(names)
}
