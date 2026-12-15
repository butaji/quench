//! Cache entries that a write clears at the write that breaks them. An entry rests on owners (the values of a
//! prototype's shape, the layouts of a prototype chain); it holds a `ClearOnRetire` subscribed to each owner, and the
//! dependent empties its cache when any of them retires. The reader table holds a dependent weakly
//! (`code_dependencies::readers`), so the entry holds it strongly, and the dependent holds its cache weakly, so no
//! cycle forms.

use super::{Value, Vm};
use crate::code_dependencies::{DependentCode, PrototypeChain};
use crate::heap::ProtoLink;
use std::cell::Cell;
use std::rc::{Rc, Weak};

/// A dependent that runs its clear once, when it retires; a retired dependent is not published again.
pub(crate) struct ClearOnRetire {
    published: Cell<bool>,
    reader_id: Cell<u64>,
    clear: Box<dyn Fn()>,
}

impl ClearOnRetire {
    /// A published dependent that runs `clear` on its owner when it retires. The owner is held weakly: a
    /// cache that holds the dependent must not keep itself alive through it.
    pub(crate) fn clearing<T: 'static>(owner: &Rc<T>, clear: impl Fn(&T) + 'static) -> Rc<Self> {
        let owner: Weak<T> = Rc::downgrade(owner);
        Rc::new(Self {
            published: Cell::new(true),
            reader_id: Cell::new(0),
            clear: Box::new(move || {
                if let Some(owner) = owner.upgrade() {
                    clear(owner.as_ref());
                }
            }),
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

    fn reader_id(&self) -> &Cell<u64> {
        &self.reader_id
    }
}

/// Holds `dependent` on the values of the prototypes of exact shape `shape`: it retires when one of them changes a
/// value (`heap::subscribe_prototype_values`). `false` where the reader table is full.
pub(crate) fn hold_values(dependent: &Rc<ClearOnRetire>, shape: u32) -> bool {
    let code: Rc<dyn DependentCode> = dependent.clone();
    crate::heap::subscribe_prototype_values(shape, &code)
}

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
        let chain = PrototypeChain {
            link: ProtoLink::of(prototype).bits(),
            depth,
        };
        self.heap.subscribe_prototype_chain(chain, &code)
    }
}
