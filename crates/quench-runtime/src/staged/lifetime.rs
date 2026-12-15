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

pub use confined::{Confined, Evidence};
pub use held::{HeldLifetime, Passable, Proven, Returnable, StoreProof, StoredProof, StoredValue};

use super::Allocation;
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

impl Holds<Static> for Static {}
impl Holds<Region> for Static {}
impl Holds<Register> for Static {}
impl Holds<Heap> for Static {}
impl Holds<Static> for Heap {}
impl Holds<Region> for Heap {}
impl Holds<Register> for Heap {}
impl Holds<Heap> for Heap {}
impl Holds<Region> for Region {}
impl Holds<Register> for Region {}

/// Where a record's words are placed. The interpreter's tag of a `Placed` (`Placed::placement`), the form its
/// columns encode, and the form a backend dispatches on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// The image's writable data, declared once per site and zeroed, scanned by the collector as image records.
    ///
    /// Interpreter hook: the interpreter has no `StaticData` placement, and its allocation entries (`Heap::alloc_object`,
    /// `Heap::alloc_object_from_header`) take no allocation site. The keyed forms are the placement columns
    /// (`PlacementColumns`, the non-Collector placements, the form `Vm::placements` holds). No runtime reads them yet,
    /// so every interpreter record takes `Placement::Collector`.
    StaticData,
    /// The activation's stack frame: freed when the function returns, with no collector work.
    ActivationFrame,
    /// No memory: each field of the record is a variable of the activation (`Placed::Register`).
    Register,
    /// The collector's arena.
    Collector,
}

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

    /// A fresh proof of the same site, minted by the table on each query (`Plans::placed`).
    fn mint(&self) -> Self {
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

    /// The interpreter's tag of this proof: the placement a backend's allocation of the site takes.
    pub const fn placement(&self) -> Placement {
        match self {
            Self::Static(_) => Placement::StaticData,
            Self::Region(_) => Placement::ActivationFrame,
            Self::Register(_) => Placement::Register,
            Self::Heap(_) => Placement::Collector,
        }
    }

    /// A fresh placement of the same site, minted from the table's entry (`Plans::placed`).
    fn mint(&self) -> Self {
        match self {
            Self::Static(proof) => Self::Static(proof.mint()),
            Self::Region(proof) => Self::Region(proof.mint()),
            Self::Register(proof) => Self::Register(proof.mint()),
            Self::Heap(proof) => Self::Heap(proof.mint()),
        }
    }
}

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

/// The placement proof of every site the solve names, indexed by site. `placed(site, atom)` is whether the storage gives
/// the field `atom` of `site`'s records a place, the one representation a `Register` field needs. `set` is the closed
/// program set; an open solve passes `None`, proves no `Register` (its fields' uses outside the solve are unseen), and
/// proves no confinement.
pub fn plans(
    set: Option<&ProgramSet<'_>>,
    stage: &Abstract,
    solved: &[Option<Solved>],
    placed: &dyn Fn(Site, u32) -> bool,
) -> Plans {
    let confined = set.map_or_else(Confined::none, |set| Confined::compute(set, stage, solved));
    let candidates = (0..stage.sites.len()).map(|index| candidate(stage, index as Site)).collect();
    let region = containment::region_sites(stage, solved, candidates, confined.escaped());
    let proofs = (0..stage.sites.len())
        .map(|index| prove(stage, solved, (set, placed), &region, index as Site))
        .collect();
    Plans { placed: proofs, confined }
}

/// The first rule `site`'s records satisfy, in the order `Static`, `Register`, `Region`, else `Heap`. `region` is the
/// containment fixpoint's verdict (`containment::region_sites`). `Register` needs `Region`, and the proof of
/// `register::fields_only`.
fn prove(
    stage: &Abstract,
    solved: &[Option<Solved>],
    (set, placed): (Option<&ProgramSet<'_>>, &dyn Fn(Site, u32) -> bool),
    region: &[bool],
    site: Site,
) -> Placed {
    let (position, allocation) = stage.sites[site as usize];
    let origin = match position {
        Position::Allocation(owner, pc) => Some((owner, pc)),
        _ => None,
    };
    let heap = Placed::Heap(Proof::new(site, origin));
    let Some(at) = origin else {
        return heap;
    };
    if !makes_record(allocation) || stage.objects.released.contains(site as usize) {
        heap
    } else if is_static(stage, at) {
        Placed::Static(Proof::new(site, origin))
    } else if !region[site as usize] {
        heap
    } else if is_object(allocation) && set.is_some_and(|set| fields_only(set, stage, solved, site, placed)) {
        Placed::Register(Proof::new(site, origin))
    } else {
        Placed::Region(Proof::new(site, origin))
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
    pub fn from_plans(stage: &Abstract, plans: &[Placed]) -> Self {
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
