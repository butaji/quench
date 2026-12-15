//! Cache entries that a write clears at the write that breaks them. An entry rests on facts (the values of a
//! prototype's shape, the layouts of a prototype chain); it subscribes one `ClearOnRetire` to each fact, and the
//! dependent empties its entries when any of them retires. The reader table holds a dependent weakly
//! (`code_dependencies::readers`), so the cache that owns the dependent holds it strongly, and the dependent holds
//! what it clears weakly or by value, so no cycle forms.

use quench_rows::ShapeId;

use super::{FieldKey, FieldRest, NO_FIELD_RECEIVER, Value, Vm};
use crate::code_dependencies::{DependentCode, IntactFuse, PrototypeChain};
use crate::heap::ProtoLink;
use rustc_hash::FxHashMap;
use std::cell::{Cell, RefCell};
use std::hash::Hash;
use std::rc::{Rc, Weak};

/// The one dependent of every VM cache: it runs its clear once, when it retires; a retired dependent is not
/// published again.
pub struct ClearOnRetire {
    published: Cell<bool>,
    clear: Box<dyn Fn()>,
}

impl ClearOnRetire {
    /// A published dependent that runs `clear` when it retires.
    pub(crate) fn new(clear: impl Fn() + 'static) -> Rc<Self> {
        Rc::new(Self {
            published: Cell::new(true),
            clear: Box::new(clear),
        })
    }

    /// A published dependent that runs `clear` on its owner when it retires. The owner is held weakly: a
    /// cache that holds the dependent must not keep itself alive through it.
    pub(crate) fn clearing<T: 'static>(owner: &Rc<T>, clear: impl Fn(&T) + 'static) -> Rc<Self> {
        let owner: Weak<T> = Rc::downgrade(owner);
        Self::new(move || {
            if let Some(owner) = owner.upgrade() {
                clear(owner.as_ref());
            }
        })
    }
}

impl DependentCode for ClearOnRetire {
    fn is_published(&self) -> bool {
        self.published.get()
    }

    fn retire(&self) {
        if self.published.replace(false) {
            (self.clear)();
        }
    }
}

/// The facts a cache's entries rest on: the live dependent of each fact `K`, and the places `P` of the entries that
/// rest on each, once. A dependent's retirement takes the places resting on its fact, so it holds them rather than
/// the owner, and the owner's map of dependents forms no cycle.
pub(crate) struct OwnedFacts<K, P> {
    owners: RefCell<FxHashMap<K, Rc<ClearOnRetire>>>,
    resting: Rc<RefCell<FxHashMap<K, Vec<P>>>>,
}

impl<K, P> Default for OwnedFacts<K, P> {
    fn default() -> Self {
        Self {
            owners: Default::default(),
            resting: Default::default(),
        }
    }
}

impl<K: Copy + Eq + Hash + 'static, P: Copy + PartialEq + 'static> OwnedFacts<K, P> {
    /// Records that the entry at `place` rests on `key`, once.
    pub(crate) fn rest(&self, key: K, place: P) {
        let mut resting = self.resting.borrow_mut();
        let places = resting.entry(key).or_default();
        if !places.contains(&place) {
            places.push(place);
        }
    }

    /// The live dependent of `key`, published at its first fill and again after a write retired it. A new one takes
    /// the places resting on `key` when it retires and hands them, with `key`, to `clear`; `hold` subscribes it to the
    /// facts of `key`. `None` where `hold` fails (the reader table is full).
    pub(crate) fn dependent(
        &self,
        key: K,
        clear: impl Fn(K, Vec<P>) + 'static,
        hold: impl FnOnce(&Rc<ClearOnRetire>) -> bool,
    ) -> Option<Rc<ClearOnRetire>> {
        if let Some(dependent) = self.owners.borrow().get(&key).filter(|dependent| dependent.is_published()) {
            return Some(Rc::clone(dependent));
        }
        let resting = Rc::clone(&self.resting);
        let dependent = ClearOnRetire::new(move || {
            let places = resting.borrow_mut().remove(&key).unwrap_or_default();
            clear(key, places);
        });
        if !hold(&dependent) {
            return None;
        }
        self.owners.borrow_mut().insert(key, Rc::clone(&dependent));
        Some(dependent)
    }

    /// Drops every owned dependent and every resting place.
    pub(crate) fn clear(&self) {
        self.owners.borrow_mut().clear();
        self.resting.borrow_mut().clear();
    }
}

fn subscribe_values(shape: ShapeId, code: &Rc<dyn DependentCode>) -> bool {
    crate::code_dependencies::subscribe_stamps(&[crate::heap::record_prototype_values(shape)], code)
}

/// Holds `dependent` on the values of the prototypes of exact shape `shape`: it retires when one of them changes a
/// value (`heap::record_prototype_values`). `false` where the reader table is full.
pub(crate) fn hold_values(dependent: &Rc<ClearOnRetire>, shape: ShapeId) -> bool {
    let code: Rc<dyn DependentCode> = dependent.clone();
    subscribe_values(shape, &code)
}

/// Holds `dependent` on `fuse`'s proof: it retires when the proof breaks (`code_dependencies::retire_fuse`). `false`
/// where the reader table is full.
pub(crate) fn hold_fuse(dependent: &Rc<ClearOnRetire>, fuse: IntactFuse) -> bool {
    let code: Rc<dyn DependentCode> = dependent.clone();
    crate::code_dependencies::subscribe_fuse(fuse, &code)
}

/// A cache entry that its dependent empties when a fact it rests on retires, at that write: its value sits in a slot
/// the dependent takes out. A read of the entry therefore needs no check of the facts. The entry holds its dependent,
/// which holds the slot weakly.
pub(crate) struct HeldCache<T: 'static> {
    slot: Rc<RefCell<Option<T>>>,
    _dependent: Rc<ClearOnRetire>,
}

impl<T: 'static> HeldCache<T> {
    /// Keeps `value` while the facts `subscribe` holds the dependent on hold. The caller proved each fact, so a
    /// retirement of it reaches the dependent. `None` where `subscribe` fails (the reader table is full).
    pub(crate) fn hold(value: T, subscribe: impl FnOnce(&Rc<ClearOnRetire>) -> bool) -> Option<Self> {
        let slot = Rc::new(RefCell::new(Some(value)));
        let dependent = ClearOnRetire::clearing(&slot, |slot| {
            slot.take();
        });
        subscribe(&dependent).then_some(Self {
            slot,
            _dependent: dependent,
        })
    }

    /// `hold` on the fuses `fuses`: keeps `value` while each of them holds (`hold_fuse`).
    pub(crate) fn fuses(value: T, fuses: &[IntactFuse]) -> Option<Self> {
        Self::hold(value, |dependent| {
            fuses.iter().all(|&fuse| hold_fuse(dependent, fuse))
        })
    }

    /// An entry that holds nothing, for a fact that could not be held: its owner keeps it, so the fact is not tried
    /// again until the owner forgets the entry.
    pub(crate) fn empty() -> Self {
        Self {
            slot: Rc::new(RefCell::new(None)),
            _dependent: ClearOnRetire::new(|| {}),
        }
    }

    /// `read` of the value, while the entry has not been emptied.
    pub(crate) fn with<R>(&self, read: impl FnOnce(&T) -> R) -> Option<R> {
        self.slot.borrow().as_ref().map(read)
    }

    /// Whether the entry has not been emptied.
    pub(crate) fn is_held(&self) -> bool {
        self.slot.borrow().is_some()
    }
}

/// The fact a cache entry rests on, as its fill proved it held by a live dependent (`Vm::rests_of`). A record that bakes
/// the entry's answer holds the same subjects (`Vm::hold_rests`), so a bake cannot carry a narrower dependency than its
/// entry: the key is the only way to make one.
#[derive(Clone, Copy)]
pub struct Rests(FieldKey);

impl Vm {
    /// Holds `dependent` on the layouts of the `depth` prototypes from `prototype` (`Heap::subscribe_prototype_chain`),
    /// which marks each a prototype first. `false` where the reader table is full.
    pub(crate) fn hold_chain(
        &mut self,
        prototype: Value,
        depth: u8,
        dependent: &Rc<ClearOnRetire>,
    ) -> bool {
        let code: Rc<dyn DependentCode> = dependent.clone();
        self.hold_chain_code(prototype, depth, &code)
    }

    /// `hold_chain` for any dependent code, such as a record's hint.
    fn hold_chain_code(&mut self, prototype: Value, depth: u8, code: &Rc<dyn DependentCode>) -> bool {
        let chain = PrototypeChain {
            link: ProtoLink::of(prototype).bits(),
            depth,
        };
        let stamps = self.heap.record_prototype_chain(chain);
        crate::code_dependencies::subscribe_stamps(stamps.as_slice(), code)
    }

    /// Holds `code` on the subjects `rests` names: the values of its holder shape, for a data answer
    /// (`subscribe_values`), and the chain of its depth from its link. `false` where a reader table is full.
    pub fn hold_rests(&mut self, rests: Rests, code: &Rc<dyn DependentCode>) -> bool {
        let key = rests.0;
        if let Some(shape) = key.holder_shape() && !subscribe_values(shape, code) {
            return false;
        }
        key.depth() == 0 || self.hold_chain_code(key.link().prototype(), key.depth(), code)
    }

    /// The `Rests` of `key`, once its live dependent holds it (`field_fact_dependent`). `None` where the reader table is full.
    pub(in crate::vm) fn rests_of(&mut self, key: FieldKey) -> Option<Rests> {
        self.field_fact_dependent(key)?;
        Some(Rests(key))
    }

    /// The `Rests` of the fact live inherited entry `index` rests on. `None` where the entry answers nothing.
    pub fn inherited_rests(&mut self, index: u32) -> Option<Rests> {
        let cache = self.inherited_cache(index).filter(|cache| cache.receiver != NO_FIELD_RECEIVER)?;
        self.rests_of(cache.fact())
    }
}

impl Vm {
    /// The live dependent of `key` (`FieldKey`), subscribed at its first fill and again after a write retired it. It
    /// retires with the values of the key's holder shape and with the chain of the key's depth from its link
    /// (`hold_rests`); its clear empties the entries resting on the key (`FieldFactTables::forget_resting_on`).
    /// `None` where the reader table is full.
    pub(in crate::vm) fn field_fact_dependent(&mut self, key: FieldKey) -> Option<Rc<ClearOnRetire>> {
        let facts = Rc::clone(&self.field.facts);
        let tables = Rc::downgrade(&self.field.tables);
        facts.dependent(
            key,
            move |fact, places| {
                if let Some(tables) = tables.upgrade() {
                    tables.borrow_mut().forget_resting_on(fact, &places);
                }
            },
            |dependent| {
                let code: Rc<dyn DependentCode> = dependent.clone();
                self.hold_rests(Rests(key), &code)
            },
        )
    }

    /// Records that the entry at `rest` rests on `key`, so the key's dependent empties it when the key's fact retires.
    pub(in crate::vm) fn rest_on(&self, key: FieldKey, rest: FieldRest) {
        self.field.facts.rest(key, rest);
    }
}
