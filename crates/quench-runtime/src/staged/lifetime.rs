//! The lifetime of each allocation the solve makes, proven from its facts alone. A record is `Static` on a closed solve
//! where its site is made in the module body's prefix, so once per program run, and no code the solve does not see
//! holds it. It is `Region` where it is made at most once per activation and no value it reaches outlives that
//! activation. It is `Register` where it is `Region` and, further, every use of it is a field access by a known atom
//! or a copy between registers (`register::fields_only`): then no memory holds it at all, and each field is a
//! variable. Every other record is `Heap`, the GC arena's.
//!
//! The proof is `Placed`: one variant per lifetime, each carrying `Proof<L>` for that lifetime's marker `L`. A `Proof`
//! has private fields and only `plans` makes one. The lifetime markers are sealed, and `Holds<D>` says which home a
//! value of one lifetime may be stored into, so a lowering can type each record's value by its proof.
//!
//! A region record's fields may hold references: the collector's stack scan is conservative (`mark_stack` reads every
//! word from its own frame up to the residual entry's), so a word in a region's stack slot marks the object it names
//! (`quench/src/aot/replay_support/collector.rs`, `Heap::mark_stack`), as it marks a value spilled to a register.

mod confined;
mod containment;
mod held;
mod register;
mod ticket;

pub use confined::{Confined, Evidence};
pub use held::{Passable, Proven, Returnable, held_of, passable, returnable};
pub use ticket::{ProofTable, Ticket};

use super::Allocation;
use quench_facts::held::HeldLifetime;
use super::abstract_flow::Solved;
use super::abstract_objects::Position;
use super::abstract_stage::{Abstract, Site};
use super::program_set::ProgramSet;
use register::{fields_only, is_object};
use std::marker::PhantomData;
use std::ops::Deref;

mod sealed {
    pub trait Sealed {}
}

/// A lifetime: where a record or a home lives. Sealed: only the four markers below implement it. `HELD` is the
/// `HeldLifetime` a value of this lifetime carries: the single place each marker's lattice point is named.
pub trait Lifetime: sealed::Sealed + Copy + std::fmt::Debug + 'static {
    const HELD: HeldLifetime;
}

/// Static data: made once per program run, in the module body's prefix, and never swept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Static;

/// The activation's stack frame: freed when its function returns, with no collector work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region;

/// The activation's variables: a `Register` record's fields are homes, and the record itself has no memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Register;

/// The collector's arena: traced by the collector and swept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heap;

macro_rules! lifetimes {
    ($($marker:ty => $held:expr),+ $(,)?) => {
        $(
            impl sealed::Sealed for $marker {}
            impl Lifetime for $marker {
                const HELD: HeldLifetime = $held;
            }
        )+
    };
}
lifetimes!(
    Static => HeldLifetime::Static,
    Region => HeldLifetime::Region,
    Register => HeldLifetime::Register,
    Heap => HeldLifetime::Heap,
);

/// A value of lifetime `Self` may be stored into a home of lifetime `D`. A static or arena value may be held by any
/// home (static data is a root, the arena is traced). A region value is held only by its own activation's homes: a
/// region or a register. No impl makes `Register` a value's lifetime, since a register-kept record has no word.
pub trait Holds<D: Lifetime>: Lifetime {}

impl<D: Lifetime> Holds<D> for Static {}
impl<D: Lifetime> Holds<D> for Heap {}
impl Holds<Region> for Region {}
impl Holds<Register> for Region {}

/// The proof of one site's records at lifetime `L`: the site, and the instruction that makes its record (`None` for a
/// construction's receiver or a host's object). Its fields are private and `plans` is the only maker. Linear: it is
/// moved where it is spent (`alloc`), and the table `Plans` mints a fresh one per query.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct Proof<L: Lifetime> {
    site: Site,
    origin: Option<(u32, u32)>,
    lifetime: PhantomData<L>,
}

/// The proof that a site's records are `Static`.
pub type StaticProof = Proof<Static>;
/// The proof that a site's records are `Region`.
pub type RegionProof = Proof<Region>;
/// The proof that a site's records keep their fields in variables.
pub type RegisterProof = Proof<Register>;
/// The proof that a site's records are in the arena.
pub type HeapProof = Proof<Heap>;

impl<L: Lifetime> Proof<L> {
    fn new(site: Site, origin: Option<(u32, u32)>) -> Self {
        Self { site, origin, lifetime: PhantomData }
    }

    /// The site this proof places.
    pub fn site(&self) -> Site {
        self.site
    }

    /// The function and pc of the instruction that makes the record, where one makes it.
    pub fn origin(&self) -> Option<(u32, u32)> {
        self.origin
    }

    /// The handle of a record this proof places, holding its `word`. Only a proof makes a handle, so a handle's
    /// lifetime is the one the solve proved for its site. The proof is spent here.
    pub fn alloc<W>(self, word: W) -> Alloc<L, W> {
        Alloc { word, proof: self }
    }

    /// A fresh proof of the same site, minted by the table on each query (`Plans::placed`). A holder of a borrowed proof
    /// mints one to spend, since a proof is never copied.
    pub fn mint(&self) -> Self {
        Self::new(self.site, self.origin)
    }
}

/// A record's word at lifetime `L`: the one typed handle a backend holds for an allocated site. The fields are private
/// and the only maker is `Proof::<L>::alloc`, so a handle exists only where its proof was made by `plans`. Its `held` is
/// the marker's `HELD`, so a handle's lifetime is the one its proof carries and no second copy of it. Linear, like its
/// proof: a handle is read by reference (`word`) and moved where its record is stored.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct Alloc<L: Lifetime, W> {
    word: W,
    proof: Proof<L>,
}

impl<L: Lifetime, W> Alloc<L, W> {
    /// The word the record is addressed by.
    pub fn word(&self) -> W
    where
        W: Copy,
    {
        self.word
    }

    /// The lifetime the record's proof gave it, as the data a row carries (`HeldLifetime`).
    pub fn held(&self) -> HeldLifetime {
        L::HELD
    }

    /// The site the record's proof places.
    pub fn site(&self) -> Site {
        self.proof.site()
    }
}

/// A site's placement, proven by `plans`: one variant per lifetime, each carrying that lifetime's proof. A backend
/// allocates a site only through this value, and its lowering's allocated value is typed by the variant. Linear.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub enum Placed {
    Static(StaticProof),
    Region(RegionProof),
    Register(RegisterProof),
    Heap(HeapProof),
}

impl Placed {
    /// The site this placement proves.
    pub fn site(&self) -> Site {
        match self {
            Self::Static(proof) => proof.site(),
            Self::Region(proof) => proof.site(),
            Self::Register(proof) => proof.site(),
            Self::Heap(proof) => proof.site(),
        }
    }

    /// The function and pc of the instruction that makes the record, where one makes it.
    pub fn origin(&self) -> Option<(u32, u32)> {
        match self {
            Self::Static(proof) => proof.origin(),
            Self::Region(proof) => proof.origin(),
            Self::Register(proof) => proof.origin(),
            Self::Heap(proof) => proof.origin(),
        }
    }

    /// A fresh placement of the same site, minted from the table's entry (`Plans::placed`), or from a borrowed one.
    pub fn mint(&self) -> Self {
        match self {
            Self::Static(proof) => Self::Static(proof.mint()),
            Self::Region(proof) => Self::Region(proof.mint()),
            Self::Register(proof) => Self::Register(proof.mint()),
            Self::Heap(proof) => Self::Heap(proof.mint()),
        }
    }
}

/// The storage query used to prove that a site and its field have one representation.
pub type FieldPlacement<'a> = &'a dyn Fn(Site, crate::bytecode::Atom) -> bool;

/// The placement proof of every site the solve names (indexed by site, as a slice), and the confinement facts the solve
/// proves of the closed program (`confined`, empty for an open solve). The table keeps its proofs; a query hands out a
/// fresh one (`placed`), so the tokens themselves are never copied.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plans {
    placed: Vec<Placed>,
    confined: Confined,
}

impl Plans {
    /// The confinement facts `plans` proved.
    pub fn confined(&self) -> &Confined {
        &self.confined
    }

    /// A fresh placement proof of `site`, minted from the table's entry. Panics where the solve names no such site.
    pub fn placed(&self, site: Site) -> Placed {
        self.placed[site as usize].mint()
    }
}

impl Deref for Plans {
    type Target = [Placed];

    fn deref(&self) -> &[Placed] {
        &self.placed
    }
}

/// A field query proves that a field has one representation. Only a
/// sealed layout also knows which initializers perform address-based stores.
pub trait FieldLayout {
    fn placed(&self, site: Site, atom: crate::bytecode::Atom) -> bool;
    fn construction(&self, site: Site, keys: &[crate::bytecode::Atom]) -> Construction;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Construction {
    Value,
    Addressed,
}

impl<F: Fn(Site, crate::bytecode::Atom) -> bool + ?Sized> FieldLayout for F {
    fn placed(&self, site: Site, atom: crate::bytecode::Atom) -> bool {
        self(site, atom)
    }

    fn construction(&self, _: Site, _: &[crate::bytecode::Atom]) -> Construction {
        Construction::Value
    }
}

impl FieldLayout for super::storage_facts::StorageFacts {
    fn placed(&self, site: Site, atom: crate::bytecode::Atom) -> bool {
        self.word_held(site, atom)
    }

    fn construction(&self, site: Site, keys: &[crate::bytecode::Atom]) -> Construction {
        if keys.iter().any(|&atom| self.word_held(site, atom)) {
            Construction::Addressed
        } else {
            Construction::Value
        }
    }
}

/// Prove lifetimes and storage requirements together. An open solve has
/// no program set and therefore proves neither registers nor confinement.
pub fn plans<L: FieldLayout + ?Sized>(
    set: Option<&ProgramSet<'_>>,
    stage: &Abstract,
    solved: &[Option<Solved>],
    layout: &L,
) -> Plans {
    let confined = set.map_or_else(Confined::none, |set| Confined::compute(set, stage, solved));
    let placed = |site, atom| layout.placed(site, atom);
    let construction = |site: Site| {
        let Position::Allocation(owner, pc) = stage.sites[site as usize].0 else { return Construction::Value };
        let Some(keys) = stage.literal_keys(site) else { return Construction::Value };
        let row = solved.get(owner as usize).and_then(Option::as_ref)
            .and_then(|body| body.before.get(pc as usize)).and_then(Option::as_ref);
        if row.is_some_and(|row| row.effect.is_none()) {
            layout.construction(site, keys)
        } else {
            Construction::Value
        }
    };
    // A once-only allocation may still need runtime writes. Include it
    // in containment analysis before choosing an address for those stores.
    let candidates = crate::bitset::BitSet::from_fn(stage.sites.len(), |index| {
        let site = index as Site;
        candidate(stage, site) || (matches!(stage.sites[index].0,
            Position::Allocation(owner, pc) if is_static(stage, (owner, pc)))
            && construction(site) == Construction::Addressed)
    });
    let region = containment::region_sites(stage, solved, candidates, confined.escaped());
    let proofs = (0..stage.sites.len())
        .map(|index| prove(stage, solved, (set, &placed), &region, index as Site, construction(index as Site)))
        .collect();
    Plans { placed: proofs, confined }
}

/// The first rule `site`'s records satisfy, in the order `Static`, `Register`, `Region`, else `Heap`. `region` is the
/// containment fixpoint's verdict (`containment::region_sites`). `Register` needs `Region`, and the proof of
/// `register::fields_only`.
fn prove(
    stage: &Abstract,
    solved: &[Option<Solved>],
    (set, placed): (Option<&ProgramSet<'_>>, FieldPlacement<'_>),
    region: &crate::bitset::BitSet,
    site: Site,
    construction: Construction,
) -> Placed {
    let (position, allocation) = stage.sites[site as usize];
    let origin = match position {
        Position::Allocation(owner, pc) => Some((owner, pc)),
        _ => None,
    };
    let heap = Placed::Heap(HeapProof::new(site, origin));
    let Some(at) = origin else {
        return heap;
    };
    if !makes_record(allocation) || stage.objects.released.contains(site as usize) {
        heap
    } else if construction == Construction::Value && is_static(stage, at) {
        Placed::Static(StaticProof::new(site, origin))
    } else if !region.contains(site as usize) {
        heap
    } else if construction == Construction::Value && is_object(allocation)
        && set.is_some_and(|set| fields_immediate(stage, site) && fields_only(set, stage, solved, site, placed))
    {
        Placed::Register(RegisterProof::new(site, origin))
    } else {
        Placed::Region(RegionProof::new(site, origin))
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

/// Each function's allocation sites with a proof other than `Heap`, by pc ascending: the solve's placements as the
/// interpreter reads them (`Vm::placements`). Its entries are `Placed` values, so it is built only from `plans`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PlacementColumns {
    functions: Vec<Vec<(u32, Placed)>>,
}

impl Clone for PlacementColumns {
    /// A copy whose entries are fresh proofs minted from these (`Placed::mint`): a proof itself is never copied.
    fn clone(&self) -> Self {
        let functions = self
            .functions
            .iter()
            .map(|entries| entries.iter().map(|(pc, placed)| (*pc, placed.mint())).collect())
            .collect();
        Self { functions }
    }
}

impl PlacementColumns {
    /// Interpreter activation records are retired directly. Unlike AOT's
    /// stack slots, they cannot contain references the collector must trace.
    pub(super) fn for_interpreter(stage: &Abstract, solved: &[Option<Solved>]) -> Self {
        let pool = plans(None, stage, solved, &|_, _| false);
        let proofs: Vec<_> = pool.iter().map(|proof| {
            let site = proof.site();
            if fields_immediate(stage, site) {
                proof.mint()
            } else {
                Placed::Heap(HeapProof::new(site, proof.origin()))
            }
        }).collect();
        Self::from_plans(stage, &proofs)
    }

    /// The columns of `plans`, each site placed by its `Position::Allocation(owner, pc)`. A `Heap` site is absent. Two
    /// sites at one pc whose proofs disagree are both dropped, so that pc is absent too.
    pub fn from_plans(stage: &Abstract, plans: &[Placed]) -> Self {
        let mut functions: Vec<Vec<(u32, Placed)>> = Vec::new();
        for (plan, (position, _)) in plans.iter().zip(stage.sites.iter()) {
            let Position::Allocation(owner, pc) = *position else {
                continue;
            };
            if matches!(plan, Placed::Heap(_)) {
                continue;
            }
            let owner = owner as usize;
            if functions.len() <= owner {
                functions.resize_with(owner + 1, Vec::new);
            }
            functions[owner].push((pc, plan.mint()));
        }
        for entries in &mut functions {
            *entries = unambiguous_by_pc(std::mem::take(entries));
        }
        Self { functions }
    }

    /// The proof of the allocation at `pc` of `function`: a binary search. `None` is the collector's arena, the one rule
    /// for an absent proof: a site with no entry takes `Placed::Heap`, and every consumer maps `None` the same way.
    pub fn at(&self, function: u32, pc: u32) -> Option<&Placed> {
        let entries = self.functions.get(function as usize)?;
        entries
            .binary_search_by_key(&pc, |entry| entry.0)
            .ok()
            .map(|index| &entries[index].1)
    }
}

fn fields_immediate(stage: &Abstract, site: Site) -> bool {
    stage
        .objects
        .fields(site)
        .all(|slot| slot.ty.is_subtype(crate::typed_ir::Type::IMMEDIATE))
        && !stage.objects.links.contains_key(&site)
        && !stage.stored_cells().any(|(owner, _)| owner == site)
}

/// `entries` sorted by pc, keeping one entry per pc, and only where the pc's entries agree.
fn unambiguous_by_pc(mut entries: Vec<(u32, Placed)>) -> Vec<(u32, Placed)> {
    entries.sort_by_key(|entry| entry.0);
    let mut kept: Vec<(u32, Placed)> = Vec::with_capacity(entries.len());
    for run in entries.chunk_by(|a, b| a.0 == b.0) {
        let (pc, first) = (run[0].0, &run[0].1);
        if run.iter().all(|entry| entry.1 == *first) {
            kept.push((pc, first.mint()));
        }
    }
    kept
}
