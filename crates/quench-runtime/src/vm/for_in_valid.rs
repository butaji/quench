//! The valid flags of the for-in states (`staged::iteration`). A state's memo word names a slot of one dense table
//! of bytes, and the slot's flag is set while the state's listed keys hold: its object has the listed shape, and no
//! collection has finished since. The slot's `Valid` owner holds the dependent that clears the flag at the write
//! that breaks the fact (a departure of the shape, `space::FOR_IN_GC` at the end of a collection), so a step reads
//! one flag and compares no word. Dropping the owner clears the flag too. Slot 0 is never set: it is the memo of a
//! state with none. Slots are never reused, so a state that names a cleared slot never reads another state's flag.

use super::cache_dependents::ClearOnRetire;
use crate::code_dependencies::{DependentCode, retire, space};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    /// One byte per slot, slot 0 included; a set byte is a valid slot.
    static FLAGS: RefCell<Vec<u8>> = RefCell::new(vec![0]);
}

/// The address of the flags, at which a step reads its state's flag (`staged::iteration::for_in_next`, at the slot
/// the state's memo names). It moves when a slot opens, so a step takes it at its own read.
pub fn base() -> u64 {
    FLAGS.with(|flags| flags.borrow().as_ptr() as u64)
}

/// A collection finished: every snapshot's keys are stale, so each open slot's dependent retires.
pub(crate) fn collected() {
    retire(space::FOR_IN_GC, 0);
}

/// A slot and its owner: the slot's flag is set while the owner lives and its dependent has not retired.
pub(crate) struct Valid {
    slot: u64,
    _dependent: Rc<ClearOnRetire>,
}

impl Valid {
    /// A new slot with its flag set, its dependent handed to `subscribe`, which holds it on the facts the state rests
    /// on. `None` where `subscribe` fails (the reader table is full); the slot is then not opened.
    pub(crate) fn hold(subscribe: impl FnOnce(&Rc<dyn DependentCode>) -> bool) -> Option<Self> {
        let slot = FLAGS.with(|flags| flags.borrow().len()) as u64;
        let dependent = ClearOnRetire::new(move || clear(slot));
        let code: Rc<dyn DependentCode> = dependent.clone();
        if !subscribe(&code) {
            return None;
        }
        FLAGS.with(|flags| flags.borrow_mut().push(1));
        Some(Self {
            slot,
            _dependent: dependent,
        })
    }

    /// The slot a state's memo names.
    pub(crate) fn slot(&self) -> u64 {
        self.slot
    }

    /// Whether the slot's flag is still set: its dependent has not retired since the slot opened.
    pub(crate) fn is_set(&self) -> bool {
        is_set(self.slot)
    }
}

impl Drop for Valid {
    fn drop(&mut self) {
        clear(self.slot);
    }
}

/// Whether the flag of `slot` is set. A table already gone (thread exit) has none set.
fn is_set(slot: u64) -> bool {
    FLAGS
        .try_with(|flags| flags.borrow().get(slot as usize) == Some(&1))
        .unwrap_or(false)
}

/// Clears the flag of `slot`: its state's listed keys no longer hold. A table already gone (thread exit) has nothing
/// to clear.
fn clear(slot: u64) {
    let _ = FLAGS.try_with(|flags| {
        if let Ok(mut flags) = flags.try_borrow_mut() {
            if let Some(flag) = flags.get_mut(slot as usize) {
                *flag = 0;
            }
        }
    });
}
