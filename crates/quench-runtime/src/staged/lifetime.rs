//! The lifetime of each allocation the solve makes, proven from its facts alone. A record is `StaticData` on a closed solve
//! where its site is made in the module body's prefix, so once per program run, and no code the solve does not see
//! holds it. It is `ActivationFrame` where it is made at most once per activation, its fields hold no reference, and no value
//! it reaches outlives that activation. Every other record is `Collector`, the GC arena's. `AllocationPlan` is built only
//! by `plans`, so a backend allocates each site through its proof.

use super::Allocation;
use super::abstract_flow::Solved;
use super::abstract_objects::Position;
use super::abstract_stage::{Abstract, Site};
use super::exits::Exits;
use crate::bitset::BitSet;
use crate::typed_ir::Type;

/// The declaration order is the wire format. Generate its inverse from the same list.
macro_rules! placements {
    ($($name:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum Placement { $($name),+ }

        impl Placement {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$name),+];

            fn decode(byte: u8) -> Option<Self> {
                Self::ALL.get(usize::from(byte)).copied()
            }
        }
    };
}

placements!(Collector, StaticData, ActivationFrame);

/// A site's proven lifetime, with the function that makes it. Its fields are private to this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllocationPlan {
    owner: Option<u32>,
    placement: Placement,
}

impl AllocationPlan {
    /// The function whose instruction makes the record; `None` for a construction's receiver or a host's object.
    pub fn owner(&self) -> Option<u32> {
        self.owner
    }

    pub fn placement(&self) -> Placement {
        self.placement
    }
}

/// The plan of every site the solve names, indexed by site.
pub fn plans(stage: &Abstract, solved: &[Option<Solved>]) -> Vec<AllocationPlan> {
    decisions(stage, solved.iter().flatten().map(Solved::exits))
        .map(|(position, placement)| {
            let owner = match position {
                Position::Allocation(owner, _) => Some(owner),
                _ => None,
            };
            AllocationPlan { owner, placement }
        })
        .collect()
}

/// Keep each decision attached to its source site. The open projection
/// consumes this stream directly, without building a second plan vector.
fn decisions<'a>(
    stage: &'a Abstract,
    exits: impl IntoIterator<Item = Exits>,
) -> impl Iterator<Item = (Position, Placement)> + 'a {
    let escaped = escaping_sites(stage, exits);
    stage.sites.iter().enumerate().map(move |(index, &(position, allocation))| {
        let placement = lifetime(stage, &escaped, index as Site, position, allocation);
        (position, placement)
    })
}

fn lifetime(
    stage: &Abstract,
    escaped: &BitSet,
    site: Site,
    position: Position,
    allocation: Allocation,
) -> Placement {
    let Position::Allocation(owner, pc) = position else {
        return Placement::Collector;
    };
    if !makes_record(allocation) || stage.objects.released.contains(site as usize) {
        Placement::Collector
    } else if stage.closed() && stage.entry_edge((owner, pc)).is_some() {
        Placement::StaticData
    } else if stage.at_most_once(owner, pc) && fields_immediate(stage, site) && !escaped.contains(site as usize) {
        Placement::ActivationFrame
    } else {
        Placement::Collector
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

/// Collect the roots once per solve. A record escaping on either exit, or
/// through a retained cell, cannot be reclaimed with its activation.
fn escaping_sites(stage: &Abstract, exits: impl IntoIterator<Item = Exits>) -> BitSet {
    let mut escaped = BitSet::default();
    if stage.sites.is_empty() {
        return escaped;
    }
    let slots = exits.into_iter()
        .flat_map(|exits| exits.normal.into_iter().chain(exits.abrupt))
        .chain(stage.objects.cells.values().copied())
        .chain(stage.objects.links.values().copied())
        .chain(stage.bindings().bound_slots());
    for value in slots.map(|slot| slot.value).chain(stage.stored_values()) {
        for &site in stage.reachable_sites(value) {
            escaped.insert_growing(site as usize);
        }
    }
    escaped
}

/// A solve of one function stores only its proven sites, even when its
/// function index is large. The count preserves trailing empty wire groups.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlacementColumns {
    functions: u32,
    entries: Box<[((u32, u32), Placement)]>,
}

impl PlacementColumns {
    /// Called once at region derivation. `Abstract::site_at` interns one
    /// site per position, so the emitted keys are already unique.
    #[cold]
    pub(super) fn solve(stage: &Abstract, exits: Exits) -> Self {
        let mut entries: Vec<_> = decisions(stage, [exits])
            .filter_map(|(position, placement)| match position {
                Position::Allocation(owner, pc) if placement != Placement::Collector => {
                    Some(((owner, pc), placement))
                }
                _ => None,
            })
            .collect();
        entries.sort_unstable_by_key(|entry| entry.0);
        let functions = entries.last().map_or(0, |&((owner, _), _)| owner + 1);
        Self { functions, entries: entries.into_boxed_slice() }
    }

    /// Preserve the image format. Each function contributes an entry
    /// count followed by its ordered (pc, placement) pairs.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&self.functions.to_le_bytes());
        let mut rest = self.entries.as_ref();
        for owner in 0..self.functions {
            let count = rest.iter().take_while(|&&((function, _), _)| function == owner).count();
            let (group, remaining) = rest.split_at(count);
            bytes.extend_from_slice(&(count as u32).to_le_bytes());
            for &((_, pc), placement) in group {
                bytes.extend_from_slice(&pc.to_le_bytes());
                bytes.push(placement as u8);
            }
            rest = remaining;
        }
        bytes
    }

    /// Check placement codes and strict ordering at the image boundary.
    #[cold]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut at = 0;
        let functions = take_u32(bytes, &mut at)?;
        if functions as usize > (bytes.len() - at) / size_of::<u32>() {
            return None;
        }
        let mut entries = Vec::new();
        for owner in 0..functions {
            let count = take_u32(bytes, &mut at)?;
            if count as usize > (bytes.len() - at) / (size_of::<u32>() + size_of::<u8>()) {
                return None;
            }
            let mut previous = None;
            for _ in 0..count {
                let pc = take_u32(bytes, &mut at)?;
                if previous.is_some_and(|last| last >= pc) {
                    return None;
                }
                let placement = Placement::decode(take_u8(bytes, &mut at)?)?;
                entries.push(((owner, pc), placement));
                previous = Some(pc);
            }
        }
        (at == bytes.len()).then(|| Self { functions, entries: entries.into_boxed_slice() })
    }

    /// Consume a solved projection at the construction edge of its owner.
    pub fn into_sites(self, owner: u32) -> impl Iterator<Item = (usize, Placement)> {
        self.entries.into_vec().into_iter().filter_map(move |((function, pc), placement)| {
            (function == owner).then_some((pc as usize, placement))
        })
    }

    pub fn at(&self, function: u32, pc: u32) -> Placement {
        self.entries
            .binary_search_by_key(&(function, pc), |entry| entry.0)
            .map_or(Placement::Collector, |index| self.entries[index].1)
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
