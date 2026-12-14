//! The lifetime of each allocation the closed world makes, proven from the solve's facts alone. A record is `Static`
//! where its site is made in the module body's prefix, so once per program run, and no code the solve does not see
//! holds it. It is `Region` where it is made at most once per activation, its fields hold no reference, and no value
//! it reaches outlives that activation. Every other record is `Heap`, the GC arena's. `AllocationPlan` is built only
//! by `plans`, so a backend allocates each site through its proof.

use super::Allocation;
use super::abstract_flow::Solved;
use super::abstract_objects::Position;
use super::abstract_stage::{Abstract, AbstractValue, Site};
use crate::typed_ir::Type;

/// Where a record lives: in static data, in its activation's stack frame, or in the GC arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifetime {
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
    /// Interpreter hook needed: the interpreter has no `StaticData` placement and no solved lifetime. Its record
    /// allocation entries take no allocation site: `Heap::alloc_object` (crates/quench-runtime/src/heap/alloc_objects.rs:39)
    /// and `Heap::alloc_object_from_header` (crates/quench-runtime/src/vm/iterators/array_steps.rs:400 calls it). The
    /// hook is a per-site `Lifetime` table the solve writes into the residual program, read at each of those entries
    /// by the site (function index and pc). Until then every interpreter record takes `Placement::Collector`.
    StaticData,
    /// The activation's stack frame: freed when the function returns, with no collector work.
    ActivationFrame,
    /// The collector's arena.
    Collector,
}

impl Lifetime {
    /// The placement a record of this lifetime takes. The sole mapping: every backend's allocation of a site reads it.
    pub const fn placement(self) -> Placement {
        match self {
            Self::Static => Placement::StaticData,
            Self::Region => Placement::ActivationFrame,
            Self::Heap => Placement::Collector,
        }
    }
}

/// A site's proven lifetime, with the function that makes it. Its fields are private to this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllocationPlan {
    owner: Option<u32>,
    lifetime: Lifetime,
}

impl AllocationPlan {
    /// The function whose instruction makes the record; `None` for a construction's receiver or a host's object.
    pub fn owner(&self) -> Option<u32> {
        self.owner
    }

    pub fn lifetime(&self) -> Lifetime {
        self.lifetime
    }
}

/// The plan of every site the solve names, indexed by site.
pub fn plans(stage: &Abstract, solved: &[Option<Solved>]) -> Vec<AllocationPlan> {
    (0..stage.sites.len())
        .map(|index| {
            let (position, _) = stage.sites[index];
            let owner = match position {
                Position::Allocation(owner, _) => Some(owner),
                _ => None,
            };
            let lifetime = lifetime(stage, solved, index as Site);
            AllocationPlan { owner, lifetime }
        })
        .collect()
}

/// The first rule `site`'s records satisfy, in the order `Static`, `Region`, else `Heap`.
fn lifetime(stage: &Abstract, solved: &[Option<Solved>], site: Site) -> Lifetime {
    let (position, allocation) = stage.sites[site as usize];
    let Position::Allocation(owner, pc) = position else {
        return Lifetime::Heap;
    };
    if !makes_record(allocation) || stage.objects.released.contains(site as usize) {
        Lifetime::Heap
    } else if stage.entry_edge((owner, pc)).is_some() {
        Lifetime::Static
    } else if stage.allocated_per_activation(owner, pc) && fields_immediate(stage, site) && !escapes(stage, solved, site) {
        Lifetime::Region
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

/// Whether every field of `site`'s records holds a value that names no record (`Type::IMMEDIATE`), and the site has
/// no link or abstract store cell. Then the record's words hold no reference a collector must trace.
fn fields_immediate(stage: &Abstract, site: Site) -> bool {
    stage
        .objects
        .cells
        .range((site, u32::MIN)..=(site, u32::MAX))
        .all(|(_, slot)| slot.ty.is_subtype(Type::IMMEDIATE))
        && !stage.objects.links.contains_key(&site)
        && !stage.stores_to(site)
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
