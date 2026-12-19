//! Call and return prims. A Lua callee runs in the same dispatch chain (its frame pushed, no Rust
//! recursion); a native runs as a Rust call and the chain continues after it. The frame prims take
//! the caller's resume point `next` and record it themselves: the one place a frame link word
//! (LuaJIT-style: one word per Lua frame instead of its `Ci` record) replaces the record.

use crate::heap::func::Func;
use crate::value::{TAG_FUNC, Value};
use crate::vm::Vm;
use crate::vm::frame::{BOUNDARY, MULTI, Next};

/// The Lua function `f`, when it is one (not a native, not a callable through `__call`).
#[inline(always)]
pub(crate) fn lua_callee(f: Value) -> Option<*mut Func> {
    let fp = f.as_ptr::<Func>();
    // SAFETY: a function value references a live function.
    (f.is(TAG_FUNC) && unsafe { (*fp).native.is_none() }).then_some(fp)
}

/// The function a value known to be one references.
#[inline(always)]
pub(crate) fn func_of(f: Value) -> *mut Func {
    f.as_ptr::<Func>()
}

/// The standard library's math.sqrt, which a call cell computes in place (`native_sqrt`).
pub const MATH_SQRT: crate::vm::NativeFn = crate::qc::native::stdlib::math_sqrt_native;

/// math.sqrt (the standard library's native) of the number `x`, when that is the call: one
/// argument, one result wanted. None: the general call.
#[inline(always)]
pub(crate) fn native_sqrt(f: Value, x: Value, nargs: usize, want: i32) -> Option<Value> {
    if !f.is(TAG_FUNC) {
        return None;
    }
    // SAFETY: a function value references a live function.
    let nf = unsafe { (*f.as_ptr::<Func>()).native }?;
    if nf as usize != MATH_SQRT as usize || nargs != 1 || want != 1 {
        return None;
    }
    let n = if x.is_int() {
        x.as_int() as f64
    } else if x.is_float() {
        x.as_float()
    } else {
        return None;
    };
    Some(Value::computed(n.sqrt()))
}

/// Results wanted by a call cell's c: c - 1, or `MULTI` (c = 0).
#[inline(always)]
pub(crate) fn want(c: usize) -> i32 {
    c as i32 - 1
}

/// The count of a cell's fixed values (arguments, results): b - 1.
#[inline(always)]
pub(crate) fn count(b: usize) -> usize {
    b - 1
}

impl Vm {
    /// The count of the values from `from` up to the top (a cell's b = 0), less `skip`.
    #[inline(always)]
    pub(crate) fn open_count(&self, from: *mut Value, skip: usize) -> usize {
        // SAFETY: an open list ends at `mtop`, at or above `from` + `skip`.
        unsafe { self.mtop.offset_from(from) as usize - skip }
    }

    /// Calls Lua closure `fp` at `func` when it receives at least its parameters, its frame needs
    /// no moving (no variable arguments beyond them) and fits the stack and the frame reservation;
    /// the caller resumes at `next`. Where the callee starts; None: the general call (`call_lua`).
    #[inline(always)]
    pub(crate) fn call_fixed(&mut self, next: *const u64, fp: *mut Func, func: *mut Value, nargs: usize, want: i32) -> Option<Next> {
        // SAFETY: `fp` is a live Lua closure; its frame is checked against the stack and the
        // frame reservation before it is written.
        unsafe {
            let fun = &*(*fp).fun;
            let base = func.add(1);
            if nargs < fun.params || nargs > fun.fixed || base.add(fun.regs) > self.hwm {
                return None;
            }
            self.save(next);
            Some(self.enter_frame(fun.entry(), base, func, want, 0))
        }
    }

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

    /// Returns `n` (at most one) results at `src` to a Lua caller wanting exactly `n`, when no
    /// upvalue of the frame at `base` is open: where the caller continues; None: `ret_frame`.
    #[inline(always)]
    pub(crate) fn ret_fast(&mut self, base: *mut Value, src: *const Value, n: usize) -> Option<Next> {
        // SAFETY: the running frame and its caller are live; the result slot is the callee's.
        unsafe {
            let ci = self.ci;
            if n > 1 || self.open_top >= base.cast_const() || (*ci).want != n as i32 {
                return None;
            }
            if n == 1 {
                *(*ci).ret = *src;
            }
            self.ci = ci.sub(1);
            Some(((*self.ci).pc, (*self.ci).base))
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

    /// The common tail call: a fixed-arity Lua callee replacing a frame that has no varargs and no
    /// open upvalues. The callee and its arguments move down over the frame (a forward copy, the
    /// destination being below the source); where the callee starts, or None for the general case.
    #[inline(always)]
    pub(crate) fn tail_lua(&mut self, base: *mut Value, func: *mut Value, nargs: usize) -> Option<Next> {
        // SAFETY: the callee and its arguments are registers of the running frame, which is live.
        unsafe {
            let fp = lua_callee(*func)?;
            if self.open_top >= base.cast_const() || (*self.ci).nvar != 0 {
                return None;
            }
            let fun = &*(*fp).fun;
            let dst = base.sub(1);
            if fun.vararg() || nargs > fun.params || base.add(fun.regs) > self.hwm {
                return None;
            }
            for k in 0..=nargs {
                *dst.add(k) = *func.add(k);
            }
            for k in nargs..fun.params {
                *base.add(k) = Value::NIL;
            }
            (*self.ci).base = base;
            Some((fun.entry(), base))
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
