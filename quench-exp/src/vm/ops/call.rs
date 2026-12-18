//! Calls and returns. A Lua callee runs in the same dispatch chain (its frame pushed, no Rust
//! recursion); a native runs as a Rust call and the chain continues after it.

use super::{after, handler};
use crate::heap::func::Func;
use crate::value::{TAG_FUNC, Value};
use crate::vm::Vm;
use crate::vm::code::I;
use crate::vm::frame::{self, BOUNDARY, MULTI, Next};
use crate::vm::run::{Status, dispatch, resume};

/// The argument count of a call at `func`: b - 1, or up to `mtop` when b = 0.
#[inline(always)]
fn arg_count(vm: &Vm, func: *mut Value, b: usize) -> usize {
    // SAFETY: with b = 0 the arguments end at `mtop`, above `func`.
    if b != 0 { b - 1 } else { unsafe { vm.mtop.offset_from(func) as usize - 1 } }
}

impl Vm {
    /// Calls the value at `func`; the caller resumes at `next` (in the frame at `base`). Where the
    /// chain continues.
    #[inline(always)]
    pub(crate) fn invoke(&mut self, next: *const u64, base: *mut Value, func: *mut Value, nargs: usize, want: i32) -> Result<Next, ()> {
        // SAFETY: the callee is a register of the frame.
        let f = unsafe { *func };
        if f.is(TAG_FUNC) {
            let fp = f.as_ptr::<Func>();
            self.save(next);
            // SAFETY: a live function.
            return match unsafe { (*fp).native } {
                None => self.push_lua(fp, func, nargs, want),
                Some(nf) => {
                    self.call_native(nf, func, nargs, want)?;
                    self.gc_point();
                    Ok((next, base))
                }
            };
        }
        self.invoke_meta(next, base, func, nargs, want)
    }

    #[cold]
    fn invoke_meta(&mut self, next: *const u64, base: *mut Value, func: *mut Value, nargs: usize, want: i32) -> Result<Next, ()> {
        self.save(next);
        let n = self.call_meta(func, nargs)?;
        self.invoke(next, base, func, n, want)
    }

    /// Returns `n` results at `src` from the running frame (whose base is `base`): where the caller
    /// continues, or None when a boundary frame returned.
    #[inline(always)]
    fn ret_frame(&mut self, base: *mut Value, src: *const Value, n: usize) -> Option<Next> {
        // SAFETY: the running frame and its caller are live; results fit below the frame's top.
        unsafe {
            if self.open_top >= base {
                self.close_upvals(base);
            }
            let ci = self.ci;
            let (dst, want) = ((*ci).ret, (*ci).want);
            std::ptr::copy(src, dst, n);
            self.adjust(dst, n, want);
            self.ci = ci.sub(1);
            if want == BOUNDARY {
                self.nret = n;
                return None;
            }
            let c = self.ci;
            Some(((*c).pc, (*c).base))
        }
    }

    /// A tail call of the value at `func`: the running frame is replaced by the callee's.
    fn tail(&mut self, next: *const u64, base: *mut Value, func: *mut Value, nargs: usize) -> Result<Option<Next>, ()> {
        // SAFETY: the callee is a register of the frame; the running frame is live.
        unsafe {
            let f = *func;
            self.save(next);
            if !f.is(TAG_FUNC) {
                let n = self.call_meta(func, nargs)?;
                return self.tail(next, base, func, n);
            }
            let fp = f.as_ptr::<Func>();
            if let Some(nf) = (*fp).native {
                self.call_native(nf, func, nargs, MULTI)?;
                let n = self.mtop.offset_from(func) as usize;
                return Ok(self.ret_frame(base, func, n));
            }
            if self.open_top >= base {
                self.close_upvals(base);
            }
            let ci = self.ci;
            let dst = (*ci).ret;
            std::ptr::copy(func, dst, nargs + 1);
            let fun = &*(*fp).fun;
            let (nb, nvar) = self.lay_frame(fun, dst, nargs)?;
            (*ci).base = nb;
            (*ci).nvar = nvar as u32;
            self.hwm = self.hwm.max(nb.add(fun.regs));
            Ok(Some((fun.entry(), nb)))
        }
    }

    /// The common tail call: a fixed-arity Lua callee replacing a frame that has no varargs and no
    /// open upvalues. The callee and its arguments move down over the frame (a forward copy, the
    /// destination being below the source); returns the new base, or None for the general case.
    #[inline(always)]
    fn tail_lua(&mut self, base: *mut Value, func: *mut Value, nargs: usize) -> Option<*mut Value> {
        // SAFETY: the callee and its arguments are registers of the running frame, which is live.
        unsafe {
            let f = *func;
            if !f.is(TAG_FUNC) || self.open_top >= base || (*self.ci).nvar != 0 {
                return None;
            }
            let fp = f.as_ptr::<Func>();
            if (*fp).native.is_some() {
                return None;
            }
            let fun = &*(*fp).fun;
            let dst = base.sub(1);
            if fun.vararg || nargs > fun.params || dst.add(1 + fun.regs) >= self.stack_end {
                return None;
            }
            for k in 0..=nargs {
                *dst.add(k) = *func.add(k);
            }
            for k in nargs..fun.params {
                *base.add(k) = Value::NIL;
            }
            (*self.ci).base = base;
            self.hwm = self.hwm.max(base.add(fun.regs));
            Some(base)
        }
    }

    /// The generic-for call: R[a+4], R[a+5], R[a+6] = R[a], R[a+1], R[a+2]; called with 2
    /// arguments for c results.
    #[inline(always)]
    pub(crate) fn tfor_call(&mut self, next: *const u64, base: *mut Value, a: usize, c: usize) -> Result<Next, ()> {
        // SAFETY: registers a..a+7 of the frame (the generic for's state and its call slots).
        let func = unsafe {
            let func = base.add(a + 4);
            std::ptr::copy_nonoverlapping(base.add(a), func, 3);
            func
        };
        self.invoke(next, base, func, 2, c as i32)
    }
}

/// Continues in the caller after a return, or ends the chain when a boundary frame returned.
macro_rules! returned {
    ($vm:ident, $r:expr) => {
        match $r {
            Some((pc, base)) => dispatch!($vm, pc, base),
            None => return Status::Done,
        }
    };
}

// A call: a Lua callee's frame is pushed in the handler itself, which stays frameless; a native
// or a `__call` goes through a handler of its own (it needs a Rust stack frame).
handler!(op_call, Call, |vm, pc, base, i| {
    // SAFETY: a register of the frame.
    let func = unsafe { base.add(i.a()) };
    // SAFETY: as above.
    let f = unsafe { *func };
    if f.is(TAG_FUNC) {
        let fp = f.as_ptr::<Func>();
        // SAFETY: a live function.
        if unsafe { (*fp).native.is_none() } {
            vm.save(after!(pc));
            let nargs = arg_count(vm, func, i.b());
            resume!(vm, vm.push_lua(fp, func, nargs, i.c() as i32 - 1))
        }
    }
    #[inline(never)]
    extern "rust-preserve-none" fn other(vm: &mut Vm, pc: *const u64, base: *mut Value) -> Status {
        let i = I(pc);
        // SAFETY: a register of the frame.
        let func = unsafe { base.add(i.a()) };
        let nargs = arg_count(vm, func, i.b());
        resume!(vm, vm.invoke(after!(pc), base, func, nargs, i.c() as i32 - 1))
    }
    become other(vm, pc, base)
});

handler!(op_tailcall, TailCall, |vm, pc, base, i| {
    // SAFETY: a register of the frame.
    let func = unsafe { base.add(i.a()) };
    let nargs = arg_count(vm, func, i.b());
    if let Some(nb) = vm.tail_lua(base, func, nargs) {
        dispatch!(vm, frame::fun(nb).entry(), nb)
    }
    #[cold]
    extern "rust-preserve-none" fn slow(vm: &mut Vm, pc: *const u64, base: *mut Value) -> Status {
        let i = I(pc);
        // SAFETY: a register of the frame.
        let func = unsafe { base.add(i.a()) };
        let nargs = arg_count(vm, func, i.b());
        match vm.tail(after!(pc), base, func, nargs) {
            Ok(r) => returned!(vm, r),
            Err(()) => return Status::Error,
        }
    }
    become slow(vm, pc, base)
});

handler!(op_return, Return, |vm, pc, base, i| {
    // SAFETY: a register of the frame; with b = 0 the results end at `mtop`.
    let src = unsafe { base.add(i.a()) };
    let n = if i.b() != 0 { i.b() - 1 } else { unsafe { vm.mtop.offset_from(src) as usize } };
    returned!(vm, vm.ret_frame(base, src, n))
});

handler!(op_return0, Return0, |vm, pc, base, i| {
    returned!(vm, vm.ret_frame(base, base, 0))
});

handler!(op_return1, Return1, |vm, pc, base, i| {
    // SAFETY: a register of the frame.
    returned!(vm, vm.ret_frame(base, unsafe { base.add(i.a()) }, 1))
});
