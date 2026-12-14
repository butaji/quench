//! The lifetime of each allocation the solve makes, proven from its facts alone. A record is `Static` on a closed solve
//! where its site is made in the module body's prefix, so once per program run, and no code the solve does not see
//! holds it. It is `Region` where it is made at most once per activation and no value it reaches outlives that
//! activation. It is `Register` where it is `Region` and, further, every use of it is a field access by a known atom
//! or a copy between registers (`register::fields_only`): then no memory holds it at all, and each field is a
//! variable. Every other record is `Heap`, the GC arena's. `PlacementProof` is built only by `plans`, so a backend
//! allocates each site through its proof.
//!
//! A region record's fields may hold references: the collector's stack scan is conservative (`mark_stack` reads every
//! word from its own frame up to the residual entry's), so a word in a region's stack slot marks the object it names
//! (`quench/src/aot/replay_support/collector.rs`, `Heap::mark_stack`), as it marks a value spilled to a register.

mod containment;
mod register;

use super::Allocation;
use super::abstract_flow::Solved;
use super::abstract_objects::Position;
use super::abstract_stage::{Abstract, Site};
use super::program_set::ProgramSet;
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
    /// `Heap::alloc_object_from_header`) take no allocation site. The keyed forms are `SiteLifetimes` (by function and
    /// pc) and `PlacementColumns` (the non-Collector placements, the form `Vm::placements` holds). No runtime reads
    /// them yet, so every interpreter record takes `Placement::Collector`.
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

/// A site's placement, proven by `plans`: the lifetime the solve proves for the record the site makes, and the placement
/// that lifetime takes. Its fields are private to this module and `plans` is the only maker, so a backend allocates a
/// site only through its proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacementProof {
    site: Site,
    owner: Option<u32>,
    pc: Option<u32>,
    lifetime: Lifetime,
    placement: Placement,
}

impl PlacementProof {
    fn new(site: Site, (owner, pc): (Option<u32>, Option<u32>), lifetime: Lifetime) -> Self {
        Self { site, owner, pc, lifetime, placement: lifetime.placement() }
    }

    /// The site this proof places.
    pub fn site(&self) -> Site {
        self.site
    }

    /// Where the site's records live: the placement a backend allocates them by.
    pub fn placement(&self) -> Placement {
        self.placement
    }

    /// The proven lifetime of the site's records.
    pub fn lifetime(&self) -> Lifetime {
        self.lifetime
    }

    /// The function whose instruction makes the record; `None` for a construction's receiver or a host's object.
    pub fn owner(&self) -> Option<u32> {
        self.owner
    }

    /// The pc of the instruction that makes the record, in its `owner`; `None` where no instruction makes it.
    pub fn pc(&self) -> Option<u32> {
        self.pc
    }
}

/// The placement proof of every site the solve names, indexed by site. `placed(site, atom)` is whether the storage gives
/// the field `atom` of `site`'s records a place, the one representation a `Register` field needs. `set` is the closed
/// program set; an open solve passes `None` and proves no `Register` (its fields' uses outside the solve are unseen).
pub fn plans(
    set: Option<&ProgramSet<'_>>,
    stage: &Abstract,
    solved: &[Option<Solved>],
    placed: &dyn Fn(Site, u32) -> bool,
) -> Vec<PlacementProof> {
    let candidates = (0..stage.sites.len()).map(|index| candidate(stage, index as Site)).collect();
    let region = containment::region_sites(stage, solved, candidates);
    (0..stage.sites.len())
        .map(|index| {
            let (position, _) = stage.sites[index];
            let (owner, pc) = match position {
                Position::Allocation(owner, pc) => (Some(owner), Some(pc)),
                _ => (None, None),
            };
            let lifetime = lifetime(stage, solved, (set, placed), &region, index as Site);
            PlacementProof::new(index as Site, (owner, pc), lifetime)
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
    pub fn new(plans: &[PlacementProof]) -> Self {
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

/// The first rule `site`'s records satisfy, in the order `Static`, `Register`, `Region`, else `Heap`. `region` is the
/// containment fixpoint's verdict (`containment::region_sites`). `Register` needs `Region`, and the proof of
/// `register::fields_only`.
fn lifetime(
    stage: &Abstract,
    solved: &[Option<Solved>],
    (set, placed): (Option<&ProgramSet<'_>>, &dyn Fn(Site, u32) -> bool),
    region: &[bool],
    site: Site,
) -> Lifetime {
    let (position, allocation) = stage.sites[site as usize];
    let Position::Allocation(owner, pc) = position else {
        return Lifetime::Heap;
    };
    if !makes_record(allocation) || stage.objects.released.contains(site as usize) {
        Lifetime::Heap
    } else if is_static(stage, (owner, pc)) {
        Lifetime::Static
    } else if region[site as usize] {
        if is_object(allocation) && set.is_some_and(|set| fields_only(set, stage, solved, site, placed)) {
            Lifetime::Register
        } else {
            Lifetime::Region
        }
    } else {
        Lifetime::Heap
    }
}

/// Whether the instruction at `(owner, pc)` makes a `Static` record: an entry edge of the module body's prefix, on a
/// closed solve only. An open solve's program is not the whole world, so no entry edge proves once-per-run.
fn is_static(stage: &Abstract, (owner, pc): (u32, u32)) -> bool {
    stage.closed() && stage.entry_edge((owner, pc)).is_some()
}

/// Whether `site` starts as a region: a record its owner's activation makes at most once (in the allocation prefix),
/// that no code the solve does not see holds, and that is not `Static`. `containment::region_sites` then demotes the
/// ones a longer-lived word holds.
fn candidate(stage: &Abstract, site: Site) -> bool {
    let (position, allocation) = stage.sites[site as usize];
    match position {
        Position::Allocation(owner, pc) => {
            makes_record(allocation)
                && !stage.objects.released.contains(site as usize)
                && !is_static(stage, (owner, pc))
                && stage.allocated_per_activation(owner, pc)
        }
        _ => false,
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

/// Each function's allocation sites that do not take `Placement::Collector`, by pc ascending: the solve's placements
/// as the interpreter reads them (`Vm::placements`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlacementColumns {
    functions: Vec<Vec<(u32, Placement)>>,
}

impl PlacementColumns {
    /// The columns of `plans`, each site placed by its `Position::Allocation(owner, pc)`. Two sites at one pc whose
    /// placements disagree are both dropped, so that pc takes `Placement::Collector`.
    pub fn from_plans(stage: &Abstract, plans: &[PlacementProof]) -> Self {
        let mut functions: Vec<Vec<(u32, Placement)>> = Vec::new();
        for (plan, (position, _)) in plans.iter().zip(stage.sites.iter()) {
            let Position::Allocation(owner, pc) = *position else {
                continue;
            };
            let placement = plan.placement();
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
    /// each entry as a u32 pc and a u8 placement code (`placement_code`).
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(self.functions.len() as u32).to_le_bytes());
        for entries in &self.functions {
            bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
            for &(pc, placement) in entries {
                bytes.extend_from_slice(&pc.to_le_bytes());
                bytes.push(placement_code(placement));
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
        let placement = placement_of(take_u8(bytes, at)?)?;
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

fn placement_code(placement: Placement) -> u8 {
    match placement {
        Placement::Collector => 0,
        Placement::StaticData => 1,
        Placement::ActivationFrame => 2,
        Placement::Register => 3,
    }
}

fn placement_of(code: u8) -> Option<Placement> {
    match code {
        0 => Some(Placement::Collector),
        1 => Some(Placement::StaticData),
        2 => Some(Placement::ActivationFrame),
        3 => Some(Placement::Register),
        _ => None,
    }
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
