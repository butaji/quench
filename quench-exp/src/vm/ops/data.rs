//! Moves, constants, upvalues, closures, varargs and the plain jumps.

use super::{after, handler, next, reg, set};
use crate::value::{TAG_FUNC, Value};
use crate::vm::Vm;
use crate::vm::frame::closure;
use crate::vm::run::dispatch;

handler!(op_move, Move, |vm, pc, base, i| {
    set(base, i.a(), reg(base, i.b()));
    next!(vm, pc, base)
});

handler!(op_loadk, LoadK, |vm, pc, base, i| {
    set(base, i.a(), i.konst(OP));
    next!(vm, pc, base)
});

handler!(op_loadi, LoadI, |vm, pc, base, i| {
    set(base, i.a(), Value::int(i.sb()));
    next!(vm, pc, base)
});

handler!(op_loadnil, LoadNil, |vm, pc, base, i| {
    for r in i.a()..=i.a() + i.b() {
        set(base, r, Value::NIL);
    }
    next!(vm, pc, base)
});

handler!(op_loadbool, LoadBool, |vm, pc, base, i| {
    set(base, i.a(), Value::bool(i.b() != 0));
    next!(vm, pc, base)
});

/// Upvalue `n` of the closure running at `base`.
#[inline(always)]
fn upval(base: *mut Value, n: usize) -> *mut Value {
    // SAFETY: the running closure has the upvalues its code names.
    unsafe { (*(*closure(base)).upval(n)).v }
}

impl Vm {
    fn make_closure(&mut self, base: *mut Value, n: usize) -> Value {
        // SAFETY: the running closure is live; its prototype has nested prototype `n`.
        unsafe {
            let parent = closure(base);
            let fun = (&(*(*parent).fun).protos)[n];
            let descs = &(*fun).upvals;
            let f = self.heap.func(fun, None, descs.len());
            for (i, d) in descs.iter().enumerate() {
                let u = if d.in_stack { self.find_upval(base.add(usize::from(d.index))) } else { (*parent).upval(usize::from(d.index)) };
                *(*f).upvals_mut().get_unchecked_mut(i) = u;
            }
            Value::ptr(TAG_FUNC, f)
        }
    }

    fn vararg(&mut self, base: *mut Value, a: usize, c: usize) -> Result<(), ()> {
        // SAFETY: the variable arguments are the `nvar` slots below the closure's copy under the
        // base; the copy is checked against the stack's end.
        unsafe {
            let nvar = (*self.ci).nvar as usize;
            let (src, dst) = (base.sub(nvar + 1), base.add(a));
            let n = if c == 0 { nvar } else { c - 1 };
            if dst.add(n) >= self.stack_end {
                self.err = self.error_at("stack overflow");
                return Err(());
            }
            std::ptr::copy(src, dst, n.min(nvar));
            for j in nvar..n {
                *dst.add(j) = Value::NIL;
            }
            if c == 0 {
                self.mtop = dst.add(n);
                self.note_written(self.mtop);
            }
            Ok(())
        }
    }
}

handler!(op_getupval, GetUpval, |vm, pc, base, i| {
    // SAFETY: an upvalue's variable is live.
    set(base, i.a(), unsafe { *upval(base, i.b()) });
    next!(vm, pc, base)
});

handler!(op_setupval, SetUpval, |vm, pc, base, i| {
    // SAFETY: as `op_getupval`.
    unsafe { *upval(base, i.b()) = reg(base, i.a()) };
    next!(vm, pc, base)
});

handler!(op_closure, Closure, |vm, pc, base, i| {
    super::step!(vm, pc, base, i => {
        let f = vm.make_closure(base, i.b());
        set(base, i.a(), f);
        vm.gc_point();
        Ok(())
    })
});

handler!(op_vararg, VarArg, |vm, pc, base, i| {
    super::step!(vm, pc, base, i => vm.vararg(base, i.a(), i.c()))
});

handler!(op_close, Close, |vm, pc, base, i| {
    // SAFETY: a register of the frame.
    vm.close_upvals(unsafe { base.add(i.a()) });
    next!(vm, pc, base)
});

handler!(op_not, Not, |vm, pc, base, i| {
    set(base, i.a(), Value::bool(!reg(base, i.b()).truthy()));
    next!(vm, pc, base)
});

handler!(op_jmp, Jmp, |vm, pc, base, i| {
    dispatch!(vm, i.target(), base)
});

handler!(op_test, Test, |vm, pc, base, i| {
    let to = if reg(base, i.a()).truthy() != (i.c() != 0) { i.target() } else { after!(pc) };
    dispatch!(vm, to, base)
});

handler!(op_testset, TestSet, |vm, pc, base, i| {
    let v = reg(base, i.b());
    if v.truthy() != (i.c() != 0) {
        dispatch!(vm, i.target(), base)
    }
    set(base, i.a(), v);
    next!(vm, pc, base)
});
