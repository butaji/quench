//! Binding times as types. A value known when the code is built is `Static`; one known while a dependency holds is
//! `Stable`; anything else is `Dyn`. Lifting goes down freely (`Static` to `Stable` to `Dyn`). Promotion goes up only
//! through a `Proven` fact, which only an edge's prover (`quench_edge::prove_*`) makes: there is no `From<Dyn<T>>` for `Static<T>` or `Stable<T, D>`.

pub use quench_edge::{Fact, Proven, ShapeId, SpaceId};

/// A value fixed when the code is built: a specializer folds it into the residual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Static<T>(T);

impl<T> Static<T> {
    /// A build-time value (a const parameter, a catalog entry, a literal of the program).
    pub const fn new(value: T) -> Self {
        Self(value)
    }
    pub const fn get(&self) -> &T {
        &self.0
    }
    pub fn into_inner(self) -> T {
        self.0
    }
}

/// What a `Stable` value depends on: invalidating it retires every residual that assumed the value.
pub trait Dependency: Copy {
    /// The dependency's identity in the registry that invalidates it.
    fn id(self) -> u64;
}

/// An owner space: one kind of dependency, whose owners are dense numbers within it (`Dep::owner`). Every space of
/// the thread is named in `spaces` once: the fixed ones, then the runtime's owner spaces, numbered from 3.
pub type Space = SpaceId;

/// The owner spaces of the thread. The table is a fixed edge: its numbers are the spaces' identities, decoded here
/// with `Space::from_raw` because they are constants, not minted at run time.
pub mod spaces {
    use super::Space;

    /// The program-wide facts (`Global`).
    pub const GLOBAL: Space = Space::from_raw(0);
    /// A shape: its field offsets and forms, and its departures.
    pub const SHAPE: Space = Space::from_raw(1);
    /// A prototype object's identity and contents.
    pub const PROTOTYPE: Space = Space::from_raw(2);
    /// A slot owner's type (`ValueArena::slot_owner`), retired by a write that widens it.
    pub const SLOT: Space = Space::from_raw(3);
    /// A heap subject's layout (`heap::Dependencies`), retired by a change of the subject.
    pub const LAYOUT: Space = Space::from_raw(4);
    /// A program's written-once root constants (`ProgramStore::record_root_constants`), by program.
    pub const ROOT_CONSTANT: Space = Space::from_raw(5);
    /// A global table's cell, by index (`heap::cell::global_values`): a slot, and a binding apart.
    pub const GLOBAL_SLOT: Space = Space::from_raw(6);
    pub const GLOBAL_BINDING: Space = Space::from_raw(7);
    /// A global table's object layout, by table.
    pub const GLOBAL_LAYOUT: Space = Space::from_raw(8);
    /// The lane's trusted `this` (`heap::this_holders`): one owner.
    pub const THIS_HOLDER: Space = Space::from_raw(9);
    /// The typed views held (`heap::view_holders`): one owner.
    pub const VIEW_HOLDER: Space = Space::from_raw(10);
    /// A prototype's values, by holder shape (`heap::cell::prototype_values`).
    pub const PROTOTYPE_VALUE: Space = Space::from_raw(11);
    /// Code whose prototype chain names no subject: one owner (`prototype_values`).
    pub const PROTOTYPE_LAYOUT: Space = Space::from_raw(12);
    /// A site's operand feedback, by the site's owner (`SpecializedRegion::site_owner`), unique across the thread's
    /// views: a feedback byte gaining a bit retires the code that read it (`retire_site_feedback`).
    pub const SITE_FEEDBACK: Space = Space::from_raw(13);
    /// A field cache site's shape set (`Vm::field_cache_index`, unique across the VM), by its lattice step: the code that
    /// read the site's set retires when the set steps up a rung (`retire_field_cache`).
    pub const FIELD_CACHE: Space = Space::from_raw(14);
    /// An intact-intrinsic fuse's proof, by fuse (`IntactFuse`): the code that rests on the proof retires when the fuse
    /// pops, drops, changes layout, or is proved for another holder (`retire_fuse`).
    pub const FUSE: Space = Space::from_raw(15);
    /// The for-in states' valid flags, by the one owner 0: retired when a collection finishes (`vm::for_in_valid::collected`).
    pub const FOR_IN_GC: Space = Space::from_raw(16);
    /// An element store row's proof that its records keep ordinary elements (`Heap::holds_ordinary_elements`): one
    /// owner, retired by every edge that breaks the fact (`retire_integrity`).
    pub const INTEGRITY: Space = Space::from_raw(17);
    /// A call site's argument observation, by the site's dense owner (`Specializations::call_site_dependency`): a widened
    /// observation retires every body and link that planned its kinds (`Vm::observe_call_arguments`).
    pub const CALL_ARGUMENTS: Space = Space::from_raw(18);
    /// The heap's finished collections, one owner (`retire_collection`): every cache that was valid for the collection
    /// count it read at its fill retires here.
    pub const COLLECTION: Space = Space::from_raw(21);
    /// The field cache table's mapping, one owner (`retire_field_table`): every pointer into it retires when the table
    /// grows or is replaced.
    pub const FIELD_TABLE: Space = Space::from_raw(19);
    /// A heap subject's chain cells (`heap::Dependencies::chain_cell`), by subject: a change to the subject retires the
    /// cells of the chains through it, and `retire_cells` retires them all.
    pub const CHAIN_CELL: Space = Space::from_raw(20);
    /// A residual memo's own registry (`tier_machine::Residuals`), not the thread's: one owner per function, so its
    /// owner numbers never name the thread's global facts (`GLOBAL`).
    pub const RESIDUAL: Space = Space::from_raw(22);
    /// Any object marked `CONSTANT_FORM` lost its mark on write (`Object::clear_constant_mark`).
    pub const CONSTANT_WRITE: Space = Space::from_raw(23);
}

/// A property slot: the index of a property in an object's property storage, as shape lookup returns it. Register,
/// frame and environment slots are other families and keep their own types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct SlotIndex(u32);

impl SlotIndex {
    /// The slot a stored word names (a record's word, a staged word).
    #[inline]
    pub const fn from_word(word: u32) -> Self {
        Self(word)
    }
    /// The slot at `index` of a property storage; a storage holds fewer than `u32::MAX` slots.
    pub fn from_usize(index: usize) -> Self {
        Self(u32::try_from(index).expect("property slot exceeds u32"))
    }
    /// This slot as an index into a property storage.
    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
    /// The word a record stores for this slot.
    #[inline]
    pub const fn word(self) -> u32 {
        self.0
    }
}

/// A dependency as the registry names it: the concrete `Dependency` snapshots and registries share. Its space is part
/// of its identity, so a shape id and a prototype id never collide, and nothing outside this crate picks raw ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dep(u64);

/// The program-wide facts a specialization may rest on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Global {
    /// The program's text: it never changes.
    ProgramText = 0,
    /// The solver's speculative operand kinds (`BindingTime::Stable`).
    OperandKinds = 1,
    /// The storage forms the layouts hold.
    LayoutForms = 2,
    /// The sites' operand feedback bytes, which only gain bits.
    OperandFeedback = 3,
    /// An AOT image's closed world: fixed for every run.
    ClosedWorld = 4,
    /// The metamethods some attached metatable has held: a set that only grows, at an attachment or a hook's
    /// write onto a metatable. A specialization that a hook's absence decided rests on it.
    MetaHooks = 5,
    /// A prototype object changed after a lookup retained nil under a metatable (the epoch the nil was retained at):
    /// a set that only gains members. A specialization that a lookup's nil decided rests on it.
    PrototypeAfterNil = 6,
    /// The shape ids were renumbered (shape compaction): every shape-keyed answer, whatever shape it names, is stale.
    ShapeTable = 7,
    /// An object's property descriptors changed in place (a side-table descriptor or an attribute of a shape-less
    /// slot): an answer about any holder of the object may be stale, whatever its shape.
    ObjectDescriptors = 8,
    /// An object's prototype or module links changed in place, without a shape change.
    PrototypeLinks = 9,
    /// A function's allocation placements were (re)published: its allocation rows take the placement they name
    /// (`Vm::retire_placements`), so every answer about a placement retires with it.
    Placements = 10,
}

impl Global {
    /// Whether the fact is about every object of the heap, so no subject names its change: a shape-keyed or
    /// object-keyed answer anywhere may rest on it (the shape table, descriptors and prototype links in place, the
    /// metamethod hooks). Its change clears what the heap derived, besides retiring its readers; a fact of one
    /// site, function or program (`OperandFeedback`, `Placements`) retires its readers alone.
    pub const fn spans_heap(self) -> bool {
        matches!(
            self,
            Global::MetaHooks
                | Global::PrototypeAfterNil
                | Global::ShapeTable
                | Global::ObjectDescriptors
                | Global::PrototypeLinks
        )
    }

    const ALL: [Global; 11] = [
        Global::ProgramText,
        Global::OperandKinds,
        Global::LayoutForms,
        Global::OperandFeedback,
        Global::ClosedWorld,
        Global::MetaHooks,
        Global::PrototypeAfterNil,
        Global::ShapeTable,
        Global::ObjectDescriptors,
        Global::PrototypeLinks,
        Global::Placements,
    ];
}

/// The bit at which a dependency's space begins: the high word of its packed id.
const SPACE_SHIFT: u32 = 32;

impl Dep {
    /// The dependency at `owner` of `space`: owners are dense within their space, so a registry keeps one flat table
    /// per space.
    pub const fn owner(space: Space, owner: u32) -> Self {
        Self((space.raw() as u64) << SPACE_SHIFT | owner as u64)
    }
    pub const fn global(fact: Global) -> Self {
        Self::owner(spaces::GLOBAL, fact as u32)
    }
    pub const fn shape(id: ShapeId) -> Self {
        Self::owner(spaces::SHAPE, id.raw())
    }
    pub const fn prototype(id: u32) -> Self {
        Self::owner(spaces::PROTOTYPE, id)
    }
    /// The space of this dependency: the high word of the packed id `owner` builds.
    pub const fn space(self) -> Space {
        Space::from_raw((self.0 >> SPACE_SHIFT) as u32)
    }
    /// The owner's number within its space.
    pub const fn index(self) -> u32 {
        self.0 as u32
    }
    /// The program-wide fact this dependency is, if it is one (`Dep::global`).
    pub const fn global_fact(self) -> Option<Global> {
        if self.space().raw() != spaces::GLOBAL.raw() {
            return None;
        }
        let index = self.index() as usize;
        if index < Global::ALL.len() { Some(Global::ALL[index]) } else { None }
    }
    /// Whether this dependency is a heap-wide fact (`Global::spans_heap`).
    pub const fn spans_heap(self) -> bool {
        match self.global_fact() {
            Some(fact) => fact.spans_heap(),
            None => false,
        }
    }
}

impl Dependency for Dep {
    fn id(self) -> u64 {
        self.0
    }
}

/// The version of a dependency. It advances each time the dependency changes; a value folded at a generation holds
/// only while that generation is still current.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Generation(pub u64);

impl Generation {
    /// The generation a dependency starts at.
    pub const INITIAL: Generation = Generation(1);
}

/// A dependency at a generation: what a folded value rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp {
    pub dependency: Dep,
    pub generation: Generation,
}

impl Stamp {
    /// Evidence is a set of dependency generations. Two generations of one
    /// dependency stay distinct so the older one still rejects a stale plan.
    pub(crate) fn canonical(mut stamps: Vec<Self>) -> Vec<Self> {
        stamps.sort_unstable();
        stamps.dedup();
        stamps
    }
}

/// Keys, entries and snapshots keep one stamp or proof inline. Group storage preserves the
/// producer's order, since only key construction requests canonical set order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Evidence<T = Stamp> {
    One(T),
    Group(Box<[T]>),
}

impl Evidence {
    pub(crate) fn new(stamps: std::borrow::Cow<'_, [Stamp]>) -> Self {
        match stamps.as_ref() {
            [stamp] => Self::One(*stamp),
            _ => Self::Group(stamps.into_owned().into_boxed_slice()),
        }
    }
}

impl<T> Evidence<T> {
    pub(crate) fn as_slice(&self) -> &[T] {
        match self {
            Self::One(item) => std::slice::from_ref(item),
            Self::Group(items) => items,
        }
    }
}

/// A value fixed while `D` holds: a residual may fold it, recorded against `D` at a generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stable<T, D: Dependency> {
    value: T,
    dependency: D,
    generation: Generation,
}

impl<T, D: Dependency> Stable<T, D> {
    /// A static value is stable under any dependency, still recorded at `generation`.
    pub fn lift(value: Static<T>, dependency: D, generation: Generation) -> Self {
        Self { value: value.0, dependency, generation }
    }
    pub fn get(&self) -> &T {
        &self.value
    }
    pub fn dependency(&self) -> D {
        self.dependency
    }
    pub fn generation(&self) -> Generation {
        self.generation
    }
    /// A value fixed while `dependency` holds, taken from a proof: its value is the subject the edge checked, so a
    /// `Dyn` becomes `Stable` only with the proof that it holds. The proof is consumed.
    pub fn proved<F: Fact<Subject = T>>(proof: Proven<F>, dependency: D, generation: Generation) -> Self {
        Self { value: proof.into_subject(), dependency, generation }
    }
}

/// A value known only when the code runs: a residual computes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dyn<T>(T);

impl<T> Dyn<T> {
    pub const fn new(value: T) -> Self {
        Self(value)
    }
    /// Any static value can be used where a dynamic one is.
    pub fn lift(value: Static<T>) -> Self {
        Self(value.0)
    }
    pub fn get(&self) -> &T {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quench_edge::{Observed, SiteFact, prove_site};

    #[test]
    fn a_stable_value_is_the_subject_its_proof_holds_of() {
        let dep = Dep::owner(Space::from_raw(9), 7);
        let proof = prove_site(SiteFact::Target(7), Observed::Target(7)).expect("target 7 is 7");
        let stable = Stable::proved(proof, dep, Generation::INITIAL);
        assert_eq!(*stable.get(), Observed::Target(7));
        assert!(prove_site(SiteFact::Target(7), Observed::Target(8)).is_none());
    }
}
