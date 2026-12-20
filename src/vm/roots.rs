//! GC roots, by construction. A value Rust holds across a call that may collect must be a root,
//! and there are exactly two ways to make one; the vectors holding them are private to `vm`, so no
//! other code can push, pop or truncate them:
//!
//! - scoped (`with_roots`, `rooted`): rooted until the scope returns. The scope truncates itself
//!   after its closure returns, on every path, so an early `?` inside it cannot leak a root.
//! - pinned (`root_forever`): rooted for as long as the VM lives. Only for values installed once
//!   per VM; a value made per call must be scoped.
//!
//! Pinned roots and scopes live in separate vectors, so a scope's truncation can never drop a
//! pinned root, and an index into the pinned roots stays valid.

use super::Vm;
use crate::value::Value;

/// The handle of the scope `Vm::rooted` opened: the only way to add a scoped root inside it.
/// It cannot outlive its scope, and it adds to that scope even when nested scopes are open.
pub struct Roots {
    owner: *const Vm,
    seg: usize,
}

impl Roots {
    /// Roots `v` until the scope returns; returns `v`.
    pub(crate) fn push(&mut self, vm: &mut Vm, v: Value) -> Value {
        // SAFETY: in-crate caller passes a live value from the VM owning this scope.
        unsafe { self.push_unchecked(vm, v) }
    }
    ///
    /// # Safety
    /// `v` must be a live value owned by `vm`, and `vm` must be the VM that opened this scope.
    pub unsafe fn push_unchecked(&mut self, vm: &mut Vm, v: Value) -> Value {
        assert!(std::ptr::eq(self.owner, vm as *const Vm), "root scope belongs to a different VM");
        vm.scoped[self.seg].push(v);
        v
    }
}

impl Vm {
    /// Calls `f` with `vals` rooted, and unroots them when `f` returns, whatever it returned. (A
    /// panic that unwinds out of `f` leaves the scope open: such a VM must be discarded, as
    /// test262 does with the VM of a test that panics.)
    ///
    /// # Safety
    /// Every pointer value in `vals` must be live and owned by this VM. Values created during
    /// `f` must be rooted before any collection can occur.
    pub(crate) fn with_roots<R>(&mut self, vals: &[Value], f: impl FnOnce(&mut Vm) -> R) -> R {
        // SAFETY: internal callers root live values owned by this VM.
        unsafe { self.with_roots_unchecked(vals, f) }
    }
    /// Opens a root scope for raw values.
    ///
    /// # Safety
    /// Every pointer value in `vals` must be live and owned by this VM. Values created during `f`
    /// must be rooted before any collection can occur.
    pub unsafe fn with_roots_unchecked<R>(&mut self, vals: &[Value], f: impl FnOnce(&mut Vm) -> R) -> R {
        let seg = self.depth;
        if seg == self.scoped.len() {
            self.scoped.push(Vec::new());
        }
        self.scoped[seg].extend_from_slice(vals);
        self.depth = seg + 1;
        let r = f(self);
        self.scoped[seg].clear();
        self.depth = seg;
        r
    }

    /// Calls `f` in a scope that roots what it pushes onto its `Roots` until it returns.
    pub fn rooted<R>(&mut self, f: impl FnOnce(&mut Vm, &mut Roots) -> R) -> R {
        self.with_roots(&[], |vm| {
            let mut roots = Roots { owner: vm, seg: vm.depth - 1 };
            f(vm, &mut roots)
        })
    }

    /// Roots `v` for as long as this VM lives. For values installed once per VM (library tables,
    /// a compiler the VM keeps); never for a value made on each call.
    ///
    /// # Safety
    /// Every pointer value in `v` must be live and owned by this VM.
    pub(crate) fn root_forever(&mut self, v: Value) {
        // SAFETY: internal callers pass live values owned by this VM.
        unsafe { self.root_forever_unchecked(v) }
    }
    /// Pins one raw Value for the lifetime of this VM.
    ///
    /// # Safety
    /// Every pointer value in `v` must be live and owned by this VM.
    pub unsafe fn root_forever_unchecked(&mut self, v: Value) {
        self.pinned.push(v);
    }

    /// Roots `vs` for as long as this VM lives, as slots: returns the index of the first. Slots are
    /// never removed, so an index stays valid; `slot` reads and writes them. For a natively
    /// compiled program's globals and constants, once per VM.
    ///
    /// # Safety
    /// Every pointer value in `vs` must be live and owned by this VM.
    pub(crate) fn pin(&mut self, vs: &[Value]) -> usize {
        // SAFETY: internal callers pass live values owned by this VM.
        unsafe { self.pin_unchecked(vs) }
    }
    /// Pins raw Values as slots for the lifetime of this VM.
    ///
    /// # Safety
    /// Every pointer value in `vs` must be live and owned by this VM.
    pub unsafe fn pin_unchecked(&mut self, vs: &[Value]) -> usize {
        let base = self.pinned.len();
        self.pinned.extend_from_slice(vs);
        base
    }

    /// The pinned slot `i` (an index `pin` returned, plus an offset within its run).
    #[inline(always)]
    ///
    /// # Safety
    /// The caller must write only immediate values or live heap values owned by this VM.
    pub(crate) fn pinned_slot(&mut self, i: usize) -> &mut Value {
        // SAFETY: internal callers use an index returned by `pin`.
        unsafe { self.pinned_slot_unchecked(i) }
    }
    /// Returns a mutable raw pinned slot.
    ///
    /// # Safety
    /// The caller must use an index returned by `pin_unchecked`, and write only immediates or
    /// live heap values owned by this VM.
    pub unsafe fn pinned_slot_unchecked(&mut self, i: usize) -> &mut Value {
        &mut self.pinned[i]
    }
}

#[cfg(test)]
mod tests {
    use crate::value::Value;
    use crate::vm::Vm;

    /// Nothing is left in any scope: no open scope, and every scope's roots cleared.
    fn no_scope_left(vm: &Vm) -> bool {
        vm.depth == 0 && vm.scoped.iter().all(Vec::is_empty)
    }

    #[test]
    fn with_roots_unroots_when_f_returns_err() {
        let mut vm = Vm::new();
        let kept = vm.string(b"kept");
        let r: Result<(), Value> = vm.with_roots(&[kept], |vm| {
            let _ = vm.string(b"more");
            Err(Value::NIL)
        });
        assert!(r.is_err());
        assert!(no_scope_left(&vm), "an Err from the scope left its roots");
    }

    #[test]
    fn a_root_pushed_inside_a_nested_scope_belongs_to_its_own_scope() {
        let mut vm = Vm::new();
        vm.rooted(|vm, roots| {
            let a = vm.table();
            roots.push(vm, a);
            vm.with_roots(&[], |vm| {
                let b = vm.table();
                roots.push(vm, b);
            });
            let c = vm.table();
            roots.push(vm, c);
            // Both pushes made through the outer handle, the one inside the nested scope too, are
            // still held after the nested scope returned.
            assert_eq!(vm.scoped[0].len(), 3);
        });
        assert!(no_scope_left(&vm));
    }

    #[test]
    fn pinned_roots_outlive_scopes() {
        let mut vm = Vm::new();
        let before = vm.pinned.len();
        vm.with_roots(&[], |vm| {
            let t = vm.table();
            vm.root_forever(t);
        });
        assert_eq!(vm.pinned.len(), before + 1, "the pinned root survives its scope");
        assert!(no_scope_left(&vm));
    }

    #[test]
    #[should_panic(expected = "root scope belongs to a different VM")]
    fn roots_reject_a_different_vm() {
        let mut vm = Vm::new();
        let mut other = Vm::new();
        vm.rooted(|_, roots| {
            // Deliberately violating the owner requirement to verify the runtime guard.
            roots.push(&mut other, Value::NIL);
        });
    }
}
