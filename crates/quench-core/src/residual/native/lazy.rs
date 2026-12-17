//! A printed body that compiles once it is hot. Its closure-world calls count toward `HOT_CALLS`
//! (each loop iteration is a call, since a self tail call re-enters the body); the call that
//! reaches the threshold compiles it, and later calls run its entry. An entry that keeps
//! faulting stops being tried after `MISS_LIMIT` faults; a call that met a body not yet compiled
//! is not a fault.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::helpers::{COLD_FAULT, Ctx};
use super::ir::Body;
use super::jit::{EntryFn, Hub};
use crate::heap::Heap;
use crate::repr::word::Boxed;
use crate::residual::exec::{Func, Node, State};

/// Closure-world calls of a body before it compiles.
pub const HOT_CALLS: u32 = 1000;
/// Faults of a body's entry before it stops running natively.
const MISS_LIMIT: u32 = 64;

pub struct Lazy {
    slot: usize,
    body: Body,
    hub: Rc<RefCell<Hub>>,
    calls: Cell<u32>,
    misses: Cell<u32>,
    entry: Cell<Option<EntryFn>>,
}

impl Lazy {
    #[must_use]
    pub fn new(slot: usize, body: Body, hub: Rc<RefCell<Hub>>) -> Self {
        Self { slot, body, hub, calls: Cell::new(0), misses: Cell::new(0), entry: Cell::new(None) }
    }

    /// Counts one closure-world call; the call that reaches `HOT_CALLS` compiles the body.
    fn tick(&self) {
        let n = self.calls.get();
        if n < HOT_CALLS {
            self.calls.set(n + 1);
            if n + 1 == HOT_CALLS && let Ok(entry) = self.hub.borrow_mut().compile(self.slot, &self.body) {
                self.entry.set(Some(entry));
            }
        }
    }

    /// The result of the native entry on the frame at `base`, when it ran without a fault.
    fn run(&self, st: &mut State, base: usize) -> Option<Boxed> {
        let entry = self.entry.get()?;
        if self.misses.get() >= MISS_LIMIT {
            return None;
        }
        let arity = self.body.arity;
        let mut out = 0u64;
        let mut ctx = Ctx { heap: &mut st.heap as *mut Heap, fault: 0 };
        // SAFETY: the words are this frame's `arity` words, `out` a local word, and `ctx` the live
        // context the body's rows use (the heap is borrowed for this call only).
        let ok = unsafe { entry(&mut ctx, st.stack[base..base + arity].as_ptr().cast::<u64>(), &mut out) };
        if ok != 0 {
            return Some(Boxed::from_bits(out));
        }
        if ctx.fault != COLD_FAULT {
            self.misses.set(self.misses.get() + 1);
        }
        None
    }
}

/// Replaces the body of a printed function by the lazy node: it runs the native entry when there
/// is one, and the printed body otherwise.
pub fn wire(slot: &mut Option<Func>, lazy: Lazy) {
    let Some(f) = slot.take() else { return };
    let Func { params, variadic, captures, slots, body: fallback, label, regs, entry } = f;
    let label = if label.is_empty() { label } else { format!("[native] {label}") };
    let body: Node = Box::new(move |prog, st, base| {
        lazy.tick();
        match lazy.run(st, base) {
            Some(v) => Ok(v),
            None => fallback(prog, st, base),
        }
    });
    *slot = Some(Func { params, variadic, captures, slots, body, label, regs, entry });
}
