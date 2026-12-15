//! Weak native publications, retired by the owner they depend on: the readers of every owner space are entries of one
//! `quench_rows::Dependencies`, the thread's (`readers`), each owner a `Dep` of its space (`space`). These notifications
//! do not turn observations into unchecked read permissions.

use quench_rows::ShapeId;

use crate::{
    folded_roots::{FoldedRoots, RootedCode},
    typed_ir::{LayoutSet, Type},
};
use std::rc::{Rc, Weak};
use quench_edge::ShapeId;
use quench_rows::residual::{CensusLease, Certificate};
use quench_rows::{Dep, Stamp};

pub trait DependentCode {
    fn is_published(&self) -> bool;
    fn retire(&self);
}

/// The word a body's code reads at its invalidation points: zero while every assumption the
/// code folded holds, nonzero once a change retired it. Code that holds an assumption (a
/// Stable fact, `typed_ir::BindingTime::Stable`) pays no check per use: it reads this word
/// once at entry and again only after a call that may have changed the assumption's subject,
/// and leaves at the exact PC where it is set.
#[derive(Clone, Default)]
pub struct Invalidation(Rc<std::cell::Cell<u64>>);

impl Invalidation {
    /// The word's address, which lives as long as any holder of this invalidation.
    pub fn address(&self) -> usize {
        self.0.as_ptr() as usize
    }
    pub(crate) fn is_set(&self) -> bool {
        self.0.get() != 0
    }
    fn set(&self) {
        self.0.set(1);
    }
}

/// A dependency with no code behind it: published until something it was subscribed to
/// retires it (`PublishedCode::retire`), for proofs held as data rather than as code.
pub fn new_dependency() -> Rc<PublishedCode<()>> {
    Rc::new(PublishedCode::new(()))
}

/// Publication owns future entry; execution and recovery own independent leases.
/// No borrow of the publication survives acquiring a lease or retiring it.
pub struct PublishedCode<T> {
    code: std::cell::RefCell<Option<Rc<T>>>,
    live_code: Weak<T>,
    /// Set when the code retires, for runs already inside it, and read for its publication (`is_published`): the
    /// one flag of a publication's liveness.
    invalidation: Invalidation,
    /// The entry words to put back (`stub`) while they still hold this code's `entry`.
    entry_links: std::cell::RefCell<smallvec::SmallVec<[EntryLink; ENTRY_WORDS]>>,
    /// The heap identities its code embeds, kept alive while it is published or leased (`hold_roots`).
    roots: Rc<std::cell::RefCell<FoldedRoots>>,
    /// The exits this code counts in the thread's Jones census while it is installed (`count_exits`). Released by
    /// `release_exits`, by `retire`, or when the code drops.
    census: std::cell::RefCell<Option<CensusLease>>,
}

/// An entry word, the entry it holds, the stub it returns to, and its cell's liveness flag (`EntryCell`).
struct EntryLink {
    word: *const std::cell::Cell<usize>,
    entry: usize,
    stub: usize,
    alive: Rc<std::cell::Cell<bool>>,
}

/// The words of a view's cell that a published body owns: its `body`, its `entry` and its `scalar` entry.
const ENTRY_WORDS: usize = 3;

impl<T> PublishedCode<T> {
    /// Names an entry word whose `entry` this code retiring takes back to `stub`.
    pub(crate) fn on_retire(
        &self,
        alive: &Rc<std::cell::Cell<bool>>,
        word: &std::cell::Cell<usize>,
        entry: usize,
        stub: usize,
    ) {
        self.entry_links.borrow_mut().push(EntryLink {
            word: std::ptr::from_ref(word),
            entry,
            stub,
            alive: Rc::clone(alive),
        });
    }
    pub fn new(code: T) -> Self {
        Self::with_invalidation(code, Invalidation::default())
    }
    /// Code compiled to read `invalidation` at its invalidation points.
    pub(crate) fn with_invalidation(code: T, invalidation: Invalidation) -> Self {
        let code = Rc::new(code);
        let live_code = Rc::downgrade(&code);
        Self {
            code: std::cell::RefCell::new(Some(code)),
            live_code,
            invalidation,
            entry_links: Default::default(),
            roots: Default::default(),
            census: Default::default(),
        }
    }
    /// Counts `certificate`'s exits in the thread's Jones census while this code is installed. The lease is held here,
    /// so `release_exits`, `retire` and the code's drop each release it.
    pub fn count_exits(&self, certificate: Certificate) {
        let lease = readers::installed().add(certificate);
        *self.census.borrow_mut() = Some(lease);
    }
    /// Releases the exits `count_exits` counted, where the code leaves the census before it retires.
    pub fn release_exits(&self) {
        drop(self.census.borrow_mut().take());
    }
    /// Keeps `roots`, the heap identities its code embeds, alive until it retires: `heap` roots
    /// them at every collection (`Heap::extend_folded_roots`).
    pub fn hold_roots(self: &Rc<Self>, roots: FoldedRoots, heap: &mut crate::heap::Heap)
    where
        T: 'static,
    {
        if roots.is_empty() {
            return;
        }
        *self.roots.borrow_mut() = roots.settled();
        let code: Rc<dyn RootedCode> = self.clone();
        heap.hold_folded_roots(&code);
    }
    pub fn lease(&self) -> Option<Rc<T>> {
        self.code.borrow().clone()
    }
    #[inline(always)]
    pub fn is_published(&self) -> bool {
        !self.invalidation.is_set()
    }
    fn unlink_entries(&self) {
        for link in self.entry_links.borrow_mut().drain(..) {
            if !link.alive.get() {
                continue;
            }
            // SAFETY: `link.alive` stays true only while the `EntryCell` owning `link.word` is alive.
            let word = unsafe { &*link.word };
            if word.get() == link.entry {
                word.set(link.stub);
            }
        }
    }
    pub fn retire(&self) {
        self.invalidation.set();
        self.unlink_entries();
        self.release_exits();
        self.code.borrow_mut().take();
        if self.live_code.strong_count() == 0 {
            *self.roots.borrow_mut() = FoldedRoots::default();
        }
    }
}

impl<T> Drop for PublishedCode<T> {
    fn drop(&mut self) {
        self.unlink_entries();
        self.invalidation.set();
    }
}

impl<T> DependentCode for PublishedCode<T> {
    fn is_published(&self) -> bool {
        self.is_published()
    }
    fn retire(&self) {
        self.retire();
    }
}

impl<T: 'static> RootedCode for PublishedCode<T> {
    fn is_published(&self) -> bool {
        self.is_published() || self.live_code.strong_count() > 0
    }
    fn extend_roots(&self, roots: &mut Vec<crate::Value>) {
        self.roots.borrow().extend_roots(roots);
    }
    fn leased_roots(
        &self,
    ) -> Option<(Weak<dyn std::any::Any>, Rc<std::cell::RefCell<FoldedRoots>>)> {
        Some((
            self.live_code.clone() as Weak<dyn std::any::Any>,
            Rc::clone(&self.roots),
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotDependency {
    pub shape: ShapeId,
    pub slot: u16,
    pub ty: Type,
    /// The layouts every value of the slot is a direct object of, where the code relies on them.
    pub layout: Option<LayoutSet>,
}

/// The prototypes a Stable fact was read through: the `depth` links from the prototype the encoded
/// link `link` names (`heap::ProtoLink::bits`), nearest first, the holder last. Code holding the
/// fact holds each one's layout (`Heap::record_prototype_chain`): a change to one of them (its
/// shape, its prototype link, its integrity, a descriptor its shape does not record) or its death
/// retires the code, and a change to a prototype off the chain leaves it standing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PrototypeChain {
    pub link: u32,
    pub depth: u8,
}

/// What an `instanceof` of one constructor depends on when its code takes the constructor's
/// `prototype` as a Stable fact (`Vm::instanceof_fact`): the encoded link of that prototype and the
/// slot of the constructor's own `prototype` property in its exact shape (a write retires the
/// code, as does a departure of that shape, which an own `@@hasInstance` would be), the exact
/// shape of the holder the constructor inherits the native `@@hasInstance` from (a change of its
/// values retires the code), and the chain from the constructor itself to that holder, whose
/// lookup a new prototype or an `@@hasInstance` added on the way would change (a layout change of
/// one retires the code).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstanceofFact {
    pub link: u32,
    pub shape: ShapeId,
    pub(crate) slot: u16,
    pub holder: u32,
    pub chain: PrototypeChain,
}

impl InstanceofFact {
    /// The slot dependency on the constructor's `prototype`, an object.
    pub fn slot_dependency(self) -> SlotDependency {
        SlotDependency {
            shape: self.shape,
            slot: self.slot,
            ty: Type::DIRECT_OBJECT_FAMILY,
            layout: None,
        }
    }
}

#[path = "code_dependencies/fuses.rs"]
mod fuses;
pub(crate) use fuses::{FuseKey, Fuses, IntactFuse};
pub(crate) mod readers;
pub(crate) use readers::{
    current_stamp, memory_bytes, readers, reset, retire, retire_codes, subscribe, subscribe_stamps,
};
pub use readers::jones_count;

/// The owner spaces of the thread's readers, named once in quench-rows (`Space`): this module keeps the runtime's
/// names for them. Shape departures use quench-rows' `Space::SHAPE`, the space its stamps of a shape use, so a shape
/// is one dependency whoever holds it.
pub(crate) mod space {
    use quench_rows::Space;
    /// A shape's departure (`ValueArena::record_shape`).
    pub(crate) const SHAPE: Space = Space::SHAPE;
    /// A slot owner's type (`ValueArena::slot_owner`), retired by a write that widens it.
    pub(crate) const SLOT: Space = Space::SLOT;
    /// A heap subject's layout (`heap::Dependencies`), retired by a change of the subject.
    pub(crate) const LAYOUT: Space = Space::LAYOUT;
    /// A heap subject's chain cells (`heap::Dependencies::chain_cell`), by subject.
    pub(crate) const CHAIN_CELL: Space = Space::CHAIN_CELL;
    /// A program's written-once root constants (`ProgramStore::record_root_constants`), by program.
    pub(crate) const ROOT_CONSTANT: Space = Space::ROOT_CONSTANT;
    /// A global table's cell, by index (`heap::cell::global_values`): a slot, and a binding apart.
    pub(crate) const GLOBAL_SLOT: Space = Space::GLOBAL_SLOT;
    pub(crate) const GLOBAL_BINDING: Space = Space::GLOBAL_BINDING;
    /// A global table's object layout, by table.
    pub(crate) const GLOBAL_LAYOUT: Space = Space::GLOBAL_LAYOUT;
    /// The lane's trusted `this` (`heap::this_holders`): one owner.
    pub(crate) const THIS_HOLDER: Space = Space::THIS_HOLDER;
    /// The typed views held (`heap::view_holders`): one owner.
    pub(crate) const VIEW_HOLDER: Space = Space::VIEW_HOLDER;
    /// A prototype's values, by holder shape (`heap::cell::prototype_values`).
    pub(crate) const PROTOTYPE_VALUE: Space = Space::PROTOTYPE_VALUE;
    /// Code whose prototype chain names no subject: one owner (`prototype_values`).
    pub(crate) const PROTOTYPE_LAYOUT: Space = Space::PROTOTYPE_LAYOUT;
    /// A site's operand feedback (`retire_site_feedback`).
    pub(crate) const SITE_FEEDBACK: Space = Space::SITE_FEEDBACK;
    /// A field cache site's shape set (`retire_field_cache`).
    pub(crate) const FIELD_CACHE: Space = Space::FIELD_CACHE;
    /// An element store row's ordinary-elements fact (`retire_integrity`).
    pub(crate) const INTEGRITY: Space = Space::INTEGRITY;
    /// The heap's finished collections (`retire_collection`).
    pub(crate) const COLLECTION: Space = Space::COLLECTION;
    /// The field cache table's mapping (`retire_field_table`).
    pub(crate) const FIELD_TABLE: Space = Space::FIELD_TABLE;
    /// An intact-intrinsic fuse's proof, by fuse (`IntactFuse`): retires when the fuse pops, drops or changes layout.
    pub(crate) const PROTOTYPE: Space = Space::PROTOTYPE;
    pub(crate) const FUSE: Space = Space(20);
    /// The for-in states' valid flags, by the one owner 0: retired when a collection finishes.
    pub(crate) const FOR_IN_GC: Space = Space(21);
    /// A call site's argument observation, by the site's dense owner: a widened observation retires its plans.
    pub(crate) const CALL_ARGUMENTS: Space = Space(22);
}

/// The sole owner of `space::COLLECTION` and of `space::FIELD_TABLE`: each space has one owner, so every subscriber of
/// the space rests on this number.
const SOLE_OWNER: u32 = 0;

/// A collection finished in this thread's VM: retires every cache subscribed to `space::COLLECTION`.
pub(crate) fn retire_collection() {
    retire(space::COLLECTION, SOLE_OWNER);
}

/// The field cache table moved: retires every cache subscribed to `space::FIELD_TABLE`.
pub(crate) fn retire_field_table() {
    retire(space::FIELD_TABLE, SOLE_OWNER);
}

/// A cache's validity flag: subscribed to one owner space when the cache fills, and retired by that space's next change
/// (`DependentCode::retire`). The cache reads `is_valid` before each use, one read of a cell; the rare edge pays the
/// write, and nothing compares a counter.
pub struct Validity {
    retired: std::cell::Cell<bool>,
}

thread_local! {
    /// This thread's collection watch: the one `Validity` subscribed to `space::COLLECTION`, kept until a collection
    /// retires it (`until_collection`).
    static COLLECTION_WATCH: std::cell::RefCell<Option<Rc<Validity>>> = const { std::cell::RefCell::new(None) };
}

impl Validity {
    /// Valid until the next finished collection. The thread subscribes one such fact per collection and hands out
    /// its `Rc`: a hot path pays a clone and a flag read, and only the first call after a collection subscribes again.
    pub fn until_collection() -> Rc<Self> {
        COLLECTION_WATCH.with(|watch| {
            let mut watch = watch.borrow_mut();
            match watch.as_ref() {
                Some(valid) if valid.is_valid() => Rc::clone(valid),
                _ => {
                    let valid = Self::until(space::COLLECTION, SOLE_OWNER);
                    *watch = Some(Rc::clone(&valid));
                    valid
                }
            }
        })
    }

    /// Valid until the field cache table next moves.
    pub fn until_field_table_moves() -> Rc<Self> {
        Self::until(space::FIELD_TABLE, SOLE_OWNER)
    }

    fn until(space: quench_rows::Space, owner: u32) -> Rc<Self> {
        let validity = Rc::new(Self { retired: std::cell::Cell::new(false) });
        let code: Rc<dyn DependentCode> = validity.clone();
        // A reader table with no room cannot keep the fact, so the cache is never valid and refills each use.
        if !subscribe(space, owner, &code) {
            validity.retired.set(true);
        }
        validity
    }

    #[inline(always)]
    pub fn is_valid(&self) -> bool {
        !self.retired.get()
    }
}

impl DependentCode for Validity {
    fn is_published(&self) -> bool {
        !self.retired.get()
    }
    fn retire(&self) {
        self.retired.set(true);
    }
}

/// A site's operand feedback gained a bit (`operand_feedback::observe`): retires the code enrolled on the site.
pub fn retire_site_feedback(site: u32) {
    retire(space::SITE_FEEDBACK, site);
}

/// The stamp a site's operand feedback rests on: its gained bit retires the code that holds it (`retire_site_feedback`).
pub fn site_feedback_stamp(site: u32) -> Stamp {
    current_stamp(Dep::owner(space::SITE_FEEDBACK, site))
}

/// A field cache site's shape set stepped up a rung (`field_cache_steps`): retires the code enrolled on the site.
pub fn retire_field_cache(site: u32) {
    retire(space::FIELD_CACHE, site);
}

/// The stamp a field cache site's shape set rests on: its step retires the code that holds it (`retire_field_cache`).
pub fn field_cache_stamp(site: u32) -> Stamp {
    current_stamp(Dep::owner(space::FIELD_CACHE, site))
}

/// The one owner of `space::INTEGRITY`: an edge that breaks an element record's fact (an integrity bit, an element
/// fact, a collection) does not name the record, so every enrolled store row retires together.
const ANY_ORDINARY_ELEMENTS: u32 = 0;

/// The stamp the ordinary-elements fact an element store row rests on: an edge that breaks the fact retires it
/// (`retire_integrity`).
pub fn integrity_stamp() -> Stamp {
    current_stamp(Dep::owner(space::INTEGRITY, ANY_ORDINARY_ELEMENTS))
}

/// An edge broke the ordinary-elements fact: retires the code enrolled on it.
pub(crate) fn retire_integrity() {
    retire(space::INTEGRITY, ANY_ORDINARY_ELEMENTS);
}

/// Subscribes `code` to a prototype's dependency (`Dep::prototype(holder)`): a write to the prototype's values or layout,
/// or a shared prototype epoch, retires it (`heap::cell::prototype_values`). `false` where the reader table is full.
pub fn subscribe_prototype_hint(holder: u32, code: &Rc<dyn DependentCode>) -> bool {
    subscribe(space::PROTOTYPE, holder, code)
}

/// Subscribes `code` to a call site's argument observation (`Specializations::call_site_dependency`): its widening
/// retires `code`.
pub fn subscribe_argument_observation(dependency: quench_rows::Dep, code: &Rc<dyn DependentCode>) -> bool {
    subscribe(dependency.space(), dependency.index(), code)
}

/// A site's operand feedback gained a bit (`operand_feedback::observe`): retires the code enrolled on the site.
pub fn retire_site_feedback(site: u32) {
    retire(space::SITE_FEEDBACK, site);
}

/// Subscribes `code` to a site's operand feedback: its gained bit retires `code` (`retire_site_feedback`).
pub fn subscribe_site_feedback(site: u32, code: &Rc<dyn DependentCode>) -> bool {
    subscribe(space::SITE_FEEDBACK, site, code)
}

/// Subscribes `code` to an intact-intrinsic fuse's proof: a pop, drop or re-proof for another holder retires it
/// (`retire_fuse`).
pub(crate) fn subscribe_fuse(fuse: IntactFuse, code: &Rc<dyn DependentCode>) -> bool {
    subscribe(space::FUSE, fuse as u32, code)
}

/// A fuse's proof broke: retires the code enrolled on it. Called once the fuse table is no longer borrowed, since
/// retiring code may reach the table again.
pub(crate) fn retire_fuse(fuse: IntactFuse) {
    retire(space::FUSE, fuse as u32);
}

/// Retires the code enrolled on each fuse of `broken`, a mask of fuse bits (`Fuses::note_slot_write`).
pub(crate) fn retire_fuses(broken: u16) {
    for index in 0..IntactFuse::COUNT {
        if broken >> index & 1 != 0 {
            retire(space::FUSE, index as u32);
        }
    }
}

/// A field cache site's shape set stepped up a rung (`field_cache_steps`): retires the code enrolled on the site.
pub fn retire_field_cache(site: u32) {
    retire(space::FIELD_CACHE, site);
}

/// Subscribes `code` to a field cache site's shape set: its step retires `code` (`retire_field_cache`).
pub fn subscribe_field_cache(site: u32, code: &Rc<dyn DependentCode>) -> bool {
    subscribe(space::FIELD_CACHE, site, code)
}

#[cfg(test)]
mod tests;
