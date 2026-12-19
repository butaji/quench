//! Call and return prims. A Lua callee runs in the same dispatch chain (its frame pushed, no Rust
//! recursion); a native runs as a Rust call and the chain continues after it. The frame prims take
//! the caller's resume point `next` and record it themselves: the one place a frame link word
//! (LuaJIT-style: one word per Lua frame instead of its `Ci` record) replaces the record.

use crate::heap::func::Func;
use crate::value::{TAG_FUNC, Value};
use crate::vm::Vm;
use crate::vm::frame::{BOUNDARY, MULTI, Next};

/// The standard library's math.sqrt, which a call cell computes in place (`native_sqrt`).
pub const MATH_SQRT: crate::vm::NativeFn = crate::qc::native::stdlib::math_sqrt_native;

impl Vm {

    /// Calls Lua closure `fp` at `func`; the caller resumes at `next`.
    #[inline(always)]
    pub(crate) fn call_lua(&mut self, next: *const u64, fp: *mut Func, func: *mut Value, nargs: usize, want: i32) -> Result<Next, ()> {
        self.save(next);
        self.push_lua(fp, func, nargs, want)
    }

    /// Calls the value at `func`; the caller resumes at `next` (in the frame at `base`). Where the
    /// chain continues.
    #[inline(always)]
    pub(crate) fn invoke(&mut self, next: *const u64, base: *mut Value, func: *mut Value, nargs: usize, want: i32) -> Result<Next, ()> {
        self.save(next);
        // SAFETY: the callee is a register of the frame.
        let f = unsafe { *func };
        if !f.is(TAG_FUNC) {
            return self.invoke_meta(next, base, func, nargs, want);
        }
        let fp = f.as_ptr::<Func>();
        // SAFETY: a live function.
        match unsafe { (*fp).native } {
            None => self.push_lua(fp, func, nargs, want),
            Some(nf) => {
                self.call_native(nf, func, nargs, want)?;
                self.gc_point();
                Ok((next, base))
            }
        }
    }

    #[cold]
    fn invoke_meta(&mut self, next: *const u64, base: *mut Value, func: *mut Value, nargs: usize, want: i32) -> Result<Next, ()> {
        let n = self.call_meta(func, nargs)?;
        self.invoke(next, base, func, n, want)
    }

    /// Returns `n` results at `src` from the running frame (whose base is `base`): where the caller
    /// continues, or None when a boundary frame returned.
    #[inline(always)]
    pub(crate) fn ret_frame(&mut self, base: *mut Value, src: *const Value, n: usize) -> Option<Next> {
        // SAFETY: the running frame and its caller are live; results fit below the frame's top.
        unsafe {
            if self.open_top >= base.cast_const() {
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

    /// A tail call of the value at `func`: the running frame is replaced by the callee's. Where the
    /// chain continues, or None when a native's results returned from a boundary frame.
    pub(crate) fn tail(&mut self, next: *const u64, base: *mut Value, func: *mut Value, nargs: usize) -> Result<Option<Next>, ()> {
        self.save(next);
        // SAFETY: the callee is a register of the frame; the running frame is live.
        unsafe {
            let f = *func;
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
            if self.open_top >= base.cast_const() {
                self.close_upvals(base);
            }
            let ci = self.ci;
            let dst = (*ci).ret;
            std::ptr::copy(func, dst, nargs + 1);
            let fun = &*(*fp).fun;
            let (nb, nvar) = self.lay_frame(fun, dst, nargs)?;
            (*ci).base = nb;
            (*ci).nvar = nvar as u32;
            Ok(Some((fun.entry(), nb)))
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
