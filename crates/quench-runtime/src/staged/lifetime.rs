//! The lifetime of each allocation the solve makes, proven from its facts alone. A record is `Static` on a closed solve
//! where its site is made in the module body's prefix, so once per program run, and no code the solve does not see
//! holds it. It is `Region` where it is made at most once per activation, its fields hold no reference, and no value
//! it reaches outlives that activation. Every other record is `Heap`, the GC arena's. `AllocationPlan` is built only
//! by `plans`, so a backend allocates each site through its proof.

use super::Allocation;
use super::abstract_flow::Solved;
use super::abstract_objects::Position;
use super::abstract_stage::{Abstract, AbstractValue, Site};
use crate::typed_ir::Type;

/// One order for serialized placement columns and the interpreter's lane forms.
/// An allocation site is known only at the solve edge. Matching its plan then
/// gives each emitter the typed proof required by that placement.
macro_rules! lifetimes {
    ($($life:ident => $place:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Lifetime { $($life),+ }

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum Placement { $($place),+ }

        impl Placement {
            pub const ALL: &'static [Self] = &[$(Self::$place),+];
        }

        impl Lifetime {
            pub const fn placement(self) -> Placement {
                match self { $(Self::$life => Placement::$place),+ }
            }
        }

        $(
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            pub enum $life {}
        )+

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum AllocationPlan { $($life(Alloc<$life>)),+ }

        impl AllocationPlan {
            pub fn lifetime(&self) -> Lifetime {
                match self { $(Self::$life(_) => Lifetime::$life),+ }
            }

            pub fn site(&self) -> Site {
                match self { $(Self::$life(proof) => proof.site()),+ }
            }

            pub fn owner(&self, stage: &Abstract) -> Option<u32> {
                match stage.sites[self.site() as usize].0 {
                    Position::Allocation(owner, _) => Some(owner),
                    _ => None,
                }
            }
        }
    };
}

lifetimes! {
    Heap => Collector,
    Static => StaticData,
    Region => ActivationFrame,
}

/// An allocation of a particular lifetime. Only the solver can bind it to a site.
///
/// ```compile_fail
/// use quench_runtime::staged::lifetime::{Alloc, Region, Static};
/// fn promote(local: Alloc<Region>) -> Alloc<Static> { local }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alloc<L> {
    site: Site,
    lifetime: core::marker::PhantomData<L>,
}

impl<L> Alloc<L> {
    pub fn site(self) -> Site {
        self.site
    }

    fn new(site: Site) -> Self {
        Self { site, lifetime: core::marker::PhantomData }
    }
}

pub fn plans(stage: &Abstract, solved: &[Option<Solved>]) -> Vec<AllocationPlan> {
    (0..stage.sites.len()).map(|index| plan(stage, solved, index as Site)).collect()
}

/// Only a record with a known owner can be promoted out of the collector.
fn plan(stage: &Abstract, solved: &[Option<Solved>], site: Site) -> AllocationPlan {
    let (position, allocation) = stage.sites[site as usize];
    let Position::Allocation(owner, pc) = position else {
        return AllocationPlan::Heap(Alloc::new(site));
    };
    if makes_record(allocation) && !stage.objects.released.contains(site as usize) {
        if stage.closed() && stage.entry_edge((owner, pc)).is_some() {
            return AllocationPlan::Static(Alloc::new(site));
        }
        if stage.at_most_once(owner, pc) && fields_immediate(stage, site) && !escapes(stage, solved, site) {
            return AllocationPlan::Region(Alloc::new(site));
        }
    }
    AllocationPlan::Heap(Alloc::new(site))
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
/// or link of the program, a binding (a captured or environment slot), or an abstract store cell. On an open stage
/// the records handed to any call are `released` already (`Abstract::release`), which `lifetime` tests first, so
/// the same test holds for open and closed solves.
fn escapes(stage: &Abstract, solved: &[Option<Solved>], site: Site) -> bool {
    let names = |value: AbstractValue| stage.reachable_sites(value).contains(&site);
    solved.iter().flatten().any(|body| names(body.returned.value))
        || stage.objects.cells.values().any(|slot| names(slot.value))
        || stage.objects.links.values().any(|slot| names(slot.value))
        || stage.bindings().bound_slots().any(|slot| names(slot.value))
        || stage.stored_values().any(names)
}

/// Each function's allocation sites that do not take `Placement::Collector`, by pc ascending: the closed solve's
/// placements as the interpreter reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlacementColumns {
    functions: Vec<Vec<(u32, Placement)>>,
}

impl PlacementColumns {
    /// The columns of `plans`, each site placed by its `Position::Allocation(owner, pc)`. Two sites at one pc whose
    /// placements disagree are both dropped, so that pc takes `Placement::Collector`.
    pub fn from_plans(stage: &Abstract, plans: &[AllocationPlan]) -> Self {
        let mut functions: Vec<Vec<(u32, Placement)>> = Vec::new();
        for plan in plans {
            let Position::Allocation(owner, pc) = stage.sites[plan.site() as usize].0 else {
                continue;
            };
            let placement = plan.lifetime().placement();
            if placement == Placement::Collector {
                continue;
            }
            let owner = owner as usize;
            if functions.len() <= owner {
                functions.resize_with(owner + 1, Vec::new);
            }
            functions[owner].push((pc, placement));
        }
        for entries in &mut functions {
            *entries = unambiguous_by_pc(std::mem::take(entries));
        }
        Self { functions }
    }

    /// The bytes of these columns: a little-endian u32 function count, then per function a u32 entry count and
    /// each entry as a u32 pc and a u8 placement code.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(self.functions.len() as u32).to_le_bytes());
        for entries in &self.functions {
            bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
            for &(pc, placement) in entries {
                bytes.extend_from_slice(&pc.to_le_bytes());
                bytes.push(placement as u8);
            }
        }
        bytes
    }

    /// The columns `encode` wrote. `None` on any truncated or trailing byte, unknown placement code, or pc that is
    /// not strictly ascending within its function: the edge check.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut at = 0;
        let count = take_u32(bytes, &mut at)? as usize;
        if count > (bytes.len() - at) / 4 {
            return None;
        }
        let mut functions = Vec::with_capacity(count);
        for _ in 0..count {
            functions.push(decode_function(bytes, &mut at)?);
        }
        (at == bytes.len()).then_some(Self { functions })
    }

    /// The placement of the allocation at `pc` of `function`: a binary search, `Placement::Collector` when absent.
    pub fn at(&self, function: u32, pc: u32) -> Placement {
        let Some(entries) = self.functions.get(function as usize) else {
            return Placement::Collector;
        };
        entries
            .binary_search_by_key(&pc, |entry| entry.0)
            .map_or(Placement::Collector, |index| entries[index].1)
    }
}

/// One function's entries from `bytes` at `at`: a u32 count, then the entries, pc strictly ascending.
fn decode_function(bytes: &[u8], at: &mut usize) -> Option<Vec<(u32, Placement)>> {
    let count = take_u32(bytes, at)? as usize;
    if count > (bytes.len() - *at) / 5 {
        return None;
    }
    let mut entries: Vec<(u32, Placement)> = Vec::with_capacity(count);
    for _ in 0..count {
        let pc = take_u32(bytes, at)?;
        let placement = *Placement::ALL.get(usize::from(take_u8(bytes, at)?))?;
        if entries.last().is_some_and(|&(last, _)| last >= pc) {
            return None;
        }
        entries.push((pc, placement));
    }
    Some(entries)
}

/// `entries` sorted by pc, keeping one entry per pc, and only where the pc's entries agree.
fn unambiguous_by_pc(mut entries: Vec<(u32, Placement)>) -> Vec<(u32, Placement)> {
    entries.sort_by_key(|entry| entry.0);
    entries
        .chunk_by(|a, b| a.0 == b.0)
        .filter(|run| run.iter().all(|entry| entry.1 == run[0].1))
        .map(|run| run[0])
        .collect()
}

fn take_u8(bytes: &[u8], at: &mut usize) -> Option<u8> {
    let byte = *bytes.get(*at)?;
    *at += 1;
    Some(byte)
}

fn take_u32(bytes: &[u8], at: &mut usize) -> Option<u32> {
    let chunk: [u8; 4] = bytes.get(*at..*at + 4)?.try_into().ok()?;
    *at += 4;
    Some(u32::from_le_bytes(chunk))
}
