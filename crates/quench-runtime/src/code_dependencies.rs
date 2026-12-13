//! Weak native publications indexed by the shape or slot owner they depend on.
//! These notifications do not turn observations into unchecked read permissions.

use crate::{
    folded_roots::{FoldedRoots, RootedCode},
    typed_ir::Type,
};
use std::{
    num::NonZeroU32,
    rc::{Rc, Weak},
};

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
    #[cfg(any(test, feature = "test-support"))]
    #[quench_macros::test_visible]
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
    /// Whether `code` still holds it: read on every cache hit, so a plain flag rather than a
    /// borrow of `code`.
    published: std::cell::Cell<bool>,
    /// Set when the code retires, for runs already inside it (`Invalidation`).
    invalidation: Invalidation,
    /// The entry words to put back (`stub`) while they still hold this code's `entry`.
    entry_links: std::cell::RefCell<smallvec::SmallVec<[EntryLink; ENTRY_WORDS]>>,
    /// The heap identities its code embeds, kept alive while it is published or leased (`hold_roots`).
    roots: Rc<std::cell::RefCell<FoldedRoots>>,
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
            published: std::cell::Cell::new(true),
            invalidation,
            entry_links: Default::default(),
            roots: Default::default(),
        }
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
        self.published.get()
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
        self.code.borrow_mut().take();
        if self.live_code.strong_count() == 0 {
            *self.roots.borrow_mut() = FoldedRoots::default();
        }
        self.published.set(false);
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
        self.published.get() || self.live_code.strong_count() > 0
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
    pub shape: u32,
    pub slot: u16,
    pub ty: Type,
}

/// The prototypes a Stable fact was read through: the `depth` links from the prototype the encoded
/// link `link` names (`heap::ProtoLink::bits`), nearest first, the holder last. Code holding the
/// fact holds each one's layout (`Heap::subscribe_prototype_chain`): a change to one of them (its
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
    pub shape: u32,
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
        }
    }
}

type Link = Option<NonZeroU32>;
struct Reader {
    code: Option<Weak<dyn DependentCode>>,
    next: Link,
}

#[derive(Default)]
pub struct CodeReaders {
    heads: Vec<Link>,
    readers: Vec<Reader>,
    free: Link,
}

/// Live readers detached from a table. Finish the effect after releasing
/// the table borrow. A single reader needs no heap allocation.
#[must_use = "retire detached readers before the incompatible change"]
#[derive(Default)]
pub(crate) struct Retired(smallvec::SmallVec<[Rc<dyn DependentCode>; 1]>);

impl Retired {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn retire(self) {
        self.0.into_iter().for_each(|code| code.retire());
    }
}

impl CodeReaders {
    pub(crate) fn memory_bytes(&self) -> usize {
        self.heads.capacity() * size_of::<Link>() + self.readers.capacity() * size_of::<Reader>()
    }

    fn release(&mut self, link: NonZeroU32) -> Link {
        let reader = &mut self.readers[(link.get() - 1) as usize];
        let next = reader.next;
        reader.code = None;
        reader.next = self.free;
        self.free = Some(link);
        next
    }

    /// Publication is cold: prune expired readers and deduplicate the same code
    /// here, rather than accumulating dead weak handles on an unchanged owner.
    pub fn subscribe(&mut self, owner: u32, code: &Rc<dyn DependentCode>) -> bool {
        let owner = owner as usize;
        self.heads.resize(self.heads.len().max(owner + 1), None);
        let weak = Rc::downgrade(code);
        let mut cursor = self.heads[owner];
        let mut previous: Link = None;
        while let Some(link) = cursor {
            let reader = &self.readers[(link.get() - 1) as usize];
            let held = reader.code.as_ref().expect("a linked reader is occupied");
            if held.upgrade().is_some_and(|code| code.is_published()) {
                if Weak::ptr_eq(held, &weak) {
                    return true;
                }
                previous = cursor;
                cursor = reader.next;
            } else {
                cursor = self.release(link);
                match previous {
                    Some(previous) => self.readers[(previous.get() - 1) as usize].next = cursor,
                    None => self.heads[owner] = cursor,
                }
            }
        }
        let Some(link) = self.take_reader_slot() else {
            return false;
        };
        self.readers[(link.get() - 1) as usize] = Reader {
            code: Some(weak),
            next: self.heads[owner],
        };
        self.heads[owner] = Some(link);
        true
    }

    /// A widening visits only this owner's readers, before the incompatible effect. An owner
    /// without readers, every owner of a run without native code, is the test alone; the
    /// walk is out of line (`retire_readers`).
    /// Whether the owner had readers.
    #[inline(always)]
    pub(crate) fn retire(&mut self, owner: u32) -> bool {
        let readers = self.heads.get(owner as usize).is_some_and(Option::is_some);
        if readers {
            self.retire_readers(owner);
        }
        readers
    }

    #[inline(never)]
    fn retire_readers(&mut self, owner: u32) {
        self.take(owner).retire();
    }

    pub(crate) fn reset(&mut self) {
        self.take_all().retire();
    }

    /// Unlinks `owner`'s readers and gives the code still alive among them, for a caller to
    /// retire once it no longer holds the table these readers live in (`heap::Dependencies`).
    pub(crate) fn take(&mut self, owner: u32) -> Retired {
        let Some(head) = self.heads.get_mut(owner as usize) else {
            return Retired::default();
        };
        let mut cursor = head.take();
        let mut taken = smallvec::SmallVec::new();
        while let Some(link) = cursor {
            taken.extend(
                self.readers[(link.get() - 1) as usize]
                    .code
                    .as_ref()
                    .and_then(Weak::upgrade),
            );
            cursor = self.release(link);
        }
        Retired(taken)
    }

    /// `take` of every owner: an event no owner names.
    pub(crate) fn take_all(&mut self) -> Retired {
        let taken = self
            .readers
            .iter_mut()
            .filter_map(|reader| reader.code.take().and_then(|code| code.upgrade()))
            .collect();
        self.heads.clear();
        self.readers.clear();
        self.free = None;
        Retired(taken)
    }
}

impl Drop for CodeReaders {
    fn drop(&mut self) {
        self.reset();
    }
}

#[path = "code_dependencies/fuses.rs"]
mod fuses;
pub(crate) use fuses::{FuseKey, Fuses, IntactFuse};
mod readers;
#[cfg(test)]
mod tests;
