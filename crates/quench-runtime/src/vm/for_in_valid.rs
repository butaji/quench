//! The valid flags of the for-in states (`staged::iteration`). A state's memo word names a slot of one fixed table of
//! words, and the slot's word is that memo while the state's listed keys hold: its object has the listed shape, its
//! prototype chain keeps its layouts, and no collection has finished since. The slot's `Valid` owner holds the
//! dependents that retire the word at the write that breaks the fact (a departure of the shape, a prototype's layout,
//! `space::FOR_IN_GC` at the end of a collection), so a step reads one word and compares it with the memo.
//!
//! A memo is `generation << GENERATION_SHIFT | offset`, where `offset` is the slot's byte offset in the table. Retiring
//! a slot bumps its generation, and a slot is retired again when its owner drops and the slot returns to the free
//! list. So a memo of an earlier owner never equals the word of a reused slot, and a state that names a retired or
//! reused slot reads "invalid". The table never reallocates, so its address is fixed for the thread.

use super::cache_dependents::ClearOnRetire;
use crate::code_dependencies::{DependentCode, retire, space, subscribe};
use std::cell::RefCell;
use std::rc::Rc;

/// The slots the table holds, slot 0 included; slot 0 is never opened, it is the memo of a state with none.
const SLOTS: usize = 1 << 12;
/// The low bits of a memo that hold its slot's byte offset (`SLOTS` words of 8 bytes, below `1 << 16`).
pub(crate) const OFFSET_MASK: u64 = 0xFFFF;
const GENERATION_SHIFT: u32 = 16;
const OFFSET_SHIFT: u32 = 3;

/// The word of slot `index` at `generation`: the memo of an owner that opened the slot then.
const fn token(index: usize, generation: u64) -> u64 {
    (generation << GENERATION_SHIFT) | ((index as u64) << OFFSET_SHIFT)
}

/// The slot a memo names, which `index_of` finds in the table.
fn index_of(memo: u64) -> usize {
    ((memo & OFFSET_MASK) >> OFFSET_SHIFT) as usize
}

/// One word per slot, its current token, and the slots free to open.
struct Table {
    words: Box<[u64]>,
    free: Vec<usize>,
    next: usize,
}

impl Table {
    fn new() -> Self {
        let words = (0..SLOTS).map(|index| token(index, 1)).collect();
        Self {
            words,
            free: Vec::new(),
            next: 1,
        }
    }

    /// A slot to open: a free one, else the next unused one; `None` where the table is full.
    fn take_slot(&mut self) -> Option<usize> {
        if let Some(index) = self.free.pop() {
            return Some(index);
        }
        (self.next < SLOTS).then(|| {
            self.next += 1;
            self.next - 1
        })
    }

    /// Retires the slot of `memo` when it is still that memo: its word moves to the next generation.
    fn retire(&mut self, memo: u64) {
        let index = index_of(memo);
        if self.words[index] == memo {
            self.words[index] = token(index, (memo >> GENERATION_SHIFT) + 1);
        }
    }
}

thread_local! {
    static FLAGS: RefCell<Table> = RefCell::new(Table::new());
}

/// The address of the table's words, at which a step reads its state's memo (`staged::iteration::for_in_next`, at
/// the offset the memo names). It is fixed for the thread, so a step takes it once.
pub fn base() -> u64 {
    FLAGS.with(|table| table.borrow().words.as_ptr() as u64)
}

/// Whether `memo` is the word of its slot: its owner has not retired since it opened the slot.
pub(crate) fn holds(memo: u64) -> bool {
    FLAGS
        .try_with(|table| table.borrow().words.get(index_of(memo)) == Some(&memo))
        .unwrap_or(false)
}

/// A collection finished: every snapshot's keys are stale, so each open slot's dependent retires.
pub(crate) fn collected() {
    retire(space::FOR_IN_GC, 0);
}

/// A slot and its owner: the slot's word is the memo while the owner lives and its dependents have not retired.
pub(crate) struct Valid {
    memo: u64,
    _dependent: Rc<ClearOnRetire>,
}

impl Valid {
    /// A new slot whose word is its memo, its dependent handed to `subscribe`, which holds it on the facts the state
    /// rests on. `None` where `subscribe` fails (a reader table is full); the slot is then not opened.
    pub(crate) fn hold(subscribe: impl FnOnce(&Rc<ClearOnRetire>) -> bool) -> Option<Self> {
        let index = FLAGS.with(|table| table.borrow_mut().take_slot())?;
        let memo = FLAGS.with(|table| table.borrow().words[index]);
        let dependent = ClearOnRetire::new(move || clear(memo));
        if !subscribe(&dependent) {
            FLAGS.with(|table| table.borrow_mut().free.push(index));
            return None;
        }
        Some(Self {
            memo,
            _dependent: dependent,
        })
    }

    /// The memo a state holds to name this slot.
    pub(crate) fn memo(&self) -> u64 {
        self.memo
    }

    /// Whether the slot still holds the memo: its dependents have not retired since it opened.
    pub(crate) fn is_set(&self) -> bool {
        holds(self.memo)
    }
}

impl Drop for Valid {
    fn drop(&mut self) {
        let memo = self.memo;
        let _ = FLAGS.try_with(|table| {
            if let Ok(mut table) = table.try_borrow_mut() {
                table.retire(memo);
                table.free.push(index_of(memo));
            }
        });
    }
}

/// Retires the slot of `memo` if it still holds that memo. A table already gone (thread exit) has nothing to clear.
fn clear(memo: u64) {
    let _ = FLAGS.try_with(|table| {
        if let Ok(mut table) = table.try_borrow_mut() {
            table.retire(memo);
        }
    });
}
