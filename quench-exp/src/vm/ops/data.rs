//! Moves, constants, upvalues, closures, varargs and the plain jumps.

use super::{after, handler, jump, konst, next, reg, set};
use crate::heap::func::Func;
use crate::value::Value;
use crate::vm::Vm;
use crate::vm::run::dispatch;

handler!(op_move, |vm, pc, base, k, i| {
    set(base, i.a(), reg(base, i.b()));
    next!(vm, pc, base, k)
});

handler!(op_loadk, |vm, pc, base, k, i| {
    set(base, i.a(), konst(k, i.b()));
    next!(vm, pc, base, k)
});

handler!(op_loadi, |vm, pc, base, k, i| {
    set(base, i.a(), Value::int(i.sb()));
    next!(vm, pc, base, k)
});

handler!(op_loadnil, |vm, pc, base, k, i| {
    for r in i.a()..=i.a() + i.b() {
        set(base, r, Value::NIL);
    }
    next!(vm, pc, base, k)
});

handler!(op_loadbool, |vm, pc, base, k, i| {
    set(base, i.a(), Value::bool(i.b() != 0));
    next!(vm, pc, base, k)
});

impl Vm {
    /// Upvalue `n` of the running closure.
    #[inline(always)]
    fn upval(&self, n: usize) -> *mut Value {
        // SAFETY: the running frame is a Lua closure with the upvalues its code names.
        unsafe { (**(&(*(*self.ci).func).upvals).get_unchecked(n)).v }
    }

    #[cold]
    fn make_closure(&mut self, base: *mut Value, n: usize) -> Value {
        // SAFETY: the running closure is live; its prototype has nested prototype `n`.
        unsafe {
            let parent = (*self.ci).func;
            let fun = (&(*(*parent).fun).protos)[n];
            let upvals = (*fun)
                .upvals
                .iter()
                .map(|d| if d.in_stack { self.find_upval(base.add(usize::from(d.index))) } else { (&(*parent).upvals)[usize::from(d.index)] })
                .collect();
            self.heap.func(Func { marked: false, fun, native: None, upvals })
        }
    }

    #[cold]
    fn vararg(&mut self, base: *mut Value, a: usize, c: usize) -> Result<(), ()> {
        // SAFETY: the variable arguments are the `nvar` slots below the frame's base; the copy is
        // checked against the stack's end.
        unsafe {
            let nvar = (*self.ci).nvar as usize;
            let (src, dst) = (base.sub(nvar), base.add(a));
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

handler!(op_getupval, |vm, pc, base, k, i| {
    // SAFETY: an upvalue's variable is live.
    set(base, i.a(), unsafe { *vm.upval(i.b()) });
    next!(vm, pc, base, k)
});

handler!(op_setupval, |vm, pc, base, k, i| {
    // SAFETY: as `op_getupval`.
    unsafe { *vm.upval(i.b()) = reg(base, i.a()) };
    next!(vm, pc, base, k)
});

handler!(op_closure, |vm, pc, base, k, i| {
    let f = vm.make_closure(base, i.b());
    set(base, i.a(), f);
    vm.save(pc);
    vm.gc_point();
    next!(vm, pc, base, k)
});

handler!(op_vararg, |vm, pc, base, k, i| {
    super::step!(vm, pc, base, k, i => vm.vararg(base, i.a(), i.c()))
});

handler!(op_close, |vm, pc, base, k, i| {
    // SAFETY: a register of the frame.
    vm.close_upvals(unsafe { base.add(i.a()) });
    next!(vm, pc, base, k)
});

handler!(op_not, |vm, pc, base, k, i| {
    set(base, i.a(), Value::bool(!reg(base, i.b()).truthy()));
    next!(vm, pc, base, k)
});

handler!(op_jmp, |vm, pc, base, k, i| {
    dispatch!(vm, jump(pc, i), base, k)
});

handler!(op_test, |vm, pc, base, k, i| {
    let to = if reg(base, i.a()).truthy() != (i.c() != 0) { jump(pc, i) } else { after(pc) };
    dispatch!(vm, to, base, k)
});

handler!(op_testset, |vm, pc, base, k, i| {
    let v = reg(base, i.b());
    if v.truthy() != (i.c() != 0) {
        dispatch!(vm, jump(pc, i), base, k)
    }
    set(base, i.a(), v);
    next!(vm, pc, base, k)
});
