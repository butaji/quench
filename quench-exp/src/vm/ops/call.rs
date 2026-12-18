//! Calls and returns. A Lua callee runs in the same dispatch chain (its frame pushed, no Rust
//! recursion); a native runs as a Rust call and the chain continues after it.

use super::{after, handler};
use crate::heap::func::Func;
use crate::op::Ins;
use crate::value::{TAG_FUNC, Value};
use crate::vm::Vm;
use crate::vm::frame::{MULTI, Next};
use crate::vm::run::{Status, dispatch, resume};

/// The argument count of a call at `func`: b - 1, or up to `mtop` when b = 0.
#[inline(always)]
fn arg_count(vm: &Vm, func: *mut Value, b: usize) -> usize {
    // SAFETY: with b = 0 the arguments end at `mtop`, above `func`.
    if b != 0 { b - 1 } else { unsafe { vm.mtop.offset_from(func) as usize - 1 } }
}

impl Vm {
    /// Calls the value at `func` from the instruction at `pc`; where the chain continues.
    #[inline(always)]
    pub(crate) fn invoke(&mut self, pc: *const Ins, base: *mut Value, k: *const Value, func: *mut Value, nargs: usize, want: i32) -> Result<Next, ()> {
        // SAFETY: the callee is a register of the frame.
        let f = unsafe { *func };
        if f.is(TAG_FUNC) {
            let fp = f.as_ptr::<Func>();
            self.save(pc);
            // SAFETY: a live function.
            return match unsafe { (*fp).native } {
                None => self.push_lua(fp, func, nargs, want, false),
                Some(nf) => {
                    self.call_native(nf, func, nargs, want)?;
                    self.gc_point();
                    Ok((after(pc), base, k))
                }
            };
        }
        self.invoke_meta(pc, base, k, func, nargs, want)
    }

    #[cold]
    fn invoke_meta(&mut self, pc: *const Ins, base: *mut Value, k: *const Value, func: *mut Value, nargs: usize, want: i32) -> Result<Next, ()> {
        self.save(pc);
        let n = self.call_meta(func, nargs)?;
        self.invoke(pc, base, k, func, n, want)
    }

    /// Returns `n` results at `src` from the running frame (whose base is `base`): where the caller
    /// continues, or None when a boundary frame returned.
    #[inline(always)]
    fn ret_frame(&mut self, base: *mut Value, src: *const Value, n: usize) -> Option<Next> {
        // SAFETY: the running frame and its caller are live; results fit below the frame's top.
        unsafe {
            if self.open.last().is_some_and(|&u| (*u).v >= base) {
                self.close_upvals(base);
            }
            let ci = self.ci;
            let dst = (*ci).ret;
            std::ptr::copy(src, dst, n);
            self.adjust(dst, n, (*ci).want);
            self.ci = ci.sub(1);
            if (*ci).boundary {
                self.nret = n;
                return None;
            }
            let c = self.ci;
            Some(((*c).pc, (*c).base, (*c).k))
        }
    }

    /// A tail call of the value at `func`: the running frame is replaced by the callee's.
    fn tail(&mut self, pc: *const Ins, base: *mut Value, func: *mut Value, nargs: usize) -> Result<Option<Next>, ()> {
        // SAFETY: the callee is a register of the frame; the running frame is live.
        unsafe {
            let f = *func;
            self.save(pc);
            if !f.is(TAG_FUNC) {
                let n = self.call_meta(func, nargs)?;
                return self.tail(pc, base, func, n);
            }
            let fp = f.as_ptr::<Func>();
            if let Some(nf) = (*fp).native {
                self.call_native(nf, func, nargs, MULTI)?;
                let n = self.mtop.offset_from(func) as usize;
                return Ok(self.ret_frame(base, func, n));
            }
            self.close_upvals(base);
            let ci = self.ci;
            let dst = (*ci).ret;
            std::ptr::copy(func, dst, nargs + 1);
            let fun = &*(*fp).fun;
            let (nb, nvar) = self.lay_frame(fun, dst, nargs)?;
            let top = nb.add(fun.regs);
            (*ci).func = fp;
            (*ci).base = nb;
            (*ci).top = top;
            (*ci).k = fun.k;
            (*ci).nvar = nvar as u32;
            self.hwm = self.hwm.max(top);
            Ok(Some((fun.code.as_ptr(), nb, fun.k)))
        }
    }

    /// The generic-for call: R[a+4], R[a+5], R[a+6] = R[a], R[a+1], R[a+2]; called with 2
    /// arguments for c results.
    #[inline(always)]
    pub(crate) fn tfor_call(&mut self, pc: *const Ins, base: *mut Value, k: *const Value, a: usize, c: usize) -> Result<Next, ()> {
        // SAFETY: registers a..a+7 of the frame (the generic for's state and its call slots).
        let func = unsafe {
            let func = base.add(a + 4);
            std::ptr::copy_nonoverlapping(base.add(a), func, 3);
            func
        };
        self.invoke(pc, base, k, func, 2, c as i32)
    }
}

/// Continues in the caller after a return, or ends the chain when a boundary frame returned.
macro_rules! returned {
    ($vm:ident, $r:expr) => {
        match $r {
            Some((pc, base, k)) => dispatch!($vm, pc, base, k),
            None => return Status::Done,
        }
    };
}

handler!(op_call, |vm, pc, base, k, i| {
    // SAFETY: a register of the frame.
    let func = unsafe { base.add(i.a()) };
    let nargs = arg_count(vm, func, i.b());
    resume!(vm, vm.invoke(pc, base, k, func, nargs, i.c() as i32 - 1))
});

handler!(op_tailcall, |vm, pc, base, k, i| {
    // SAFETY: a register of the frame.
    let func = unsafe { base.add(i.a()) };
    let nargs = arg_count(vm, func, i.b());
    match vm.tail(pc, base, func, nargs) {
        Ok(r) => returned!(vm, r),
        Err(()) => return Status::Error,
    }
});

handler!(op_return, |vm, pc, base, k, i| {
    // SAFETY: a register of the frame; with b = 0 the results end at `mtop`.
    let src = unsafe { base.add(i.a()) };
    let n = if i.b() != 0 { i.b() - 1 } else { unsafe { vm.mtop.offset_from(src) as usize } };
    returned!(vm, vm.ret_frame(base, src, n))
});

handler!(op_return0, |vm, pc, base, k, i| {
    returned!(vm, vm.ret_frame(base, base, 0))
});

handler!(op_return1, |vm, pc, base, k, i| {
    // SAFETY: a register of the frame.
    returned!(vm, vm.ret_frame(base, unsafe { base.add(i.a()) }, 1))
});
