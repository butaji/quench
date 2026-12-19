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
    seg: usize,
}

impl Roots {
    /// Roots `v` until the scope returns; returns `v`.
    pub fn push(&mut self, vm: &mut Vm, v: Value) -> Value {
        vm.scoped[self.seg].push(v);
        v
    }
}

impl Vm {
    /// Calls `f` with `vals` rooted, and unroots them when `f` returns, whatever it returned. (A
    /// panic that unwinds out of `f` leaves the scope open: such a VM must be discarded, as
    /// test262 does with the VM of a test that panics.)
    pub fn with_roots<R>(&mut self, vals: &[Value], f: impl FnOnce(&mut Vm) -> R) -> R {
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
            let mut roots = Roots { seg: vm.depth - 1 };
            f(vm, &mut roots)
        })
    }

    /// Roots `v` for as long as this VM lives. For values installed once per VM (library tables,
    /// a compiler the VM keeps); never for a value made on each call.
    pub fn root_forever(&mut self, v: Value) {
        self.pinned.push(v);
    }

    /// Roots `vs` for as long as this VM lives, as slots: returns the index of the first. Slots are
    /// never removed, so an index stays valid; `slot` reads and writes them. For a natively
    /// compiled program's globals and constants, once per VM.
    pub fn pin(&mut self, vs: &[Value]) -> usize {
        let base = self.pinned.len();
        self.pinned.extend_from_slice(vs);
        base
    }

    /// The pinned slot `i` (an index `pin` returned, plus an offset within its run).
    #[inline(always)]
    pub fn pinned_slot(&mut self, i: usize) -> &mut Value {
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
    fn copy_leaves_no_root_when_its_traversal_fails() {
        let mut vm = Vm::new();
        let t = vm.table();
        let k = vm.string(b"a");
        vm.set(t, k, Value::int(1)).unwrap();
        // A key that is not in `t`: the traversal's first `next` fails, after `copy` has rooted
        // its new table.
        let missing = vm.string(b"not in t");
        assert!(crate::qc::primitives::copy_after(&mut vm, t, missing).is_err());
        assert!(no_scope_left(&vm), "copy left a root behind on its error path");
    }

    #[test]
    fn copy_leaves_no_root_on_success() {
        let mut vm = Vm::new();
        let t = vm.table();
        let k = vm.string(b"a");
        vm.set(t, k, Value::int(1)).unwrap();
        let c = crate::qc::primitives::copy_after(&mut vm, t, Value::NIL).unwrap();
        assert_eq!(vm.get(c, k), Value::int(1));
        assert!(no_scope_left(&vm));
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
}
