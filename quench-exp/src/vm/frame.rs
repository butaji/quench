//! Frames: a Lua call pushes a `Ci` (no Rust recursion); a call from Rust (`call_slot`: the API,
//! natives calling back, metamethods) pushes a boundary frame and runs a nested dispatch chain
//! until that frame returns. Results go to the callee's slot.

use super::fun::Fun;
use super::run::{Status, execute};
use super::{Args, MAX_NESTED, Name, Vm};
use crate::heap::func::{Func, UpVal};
use crate::op::Ins;
use crate::proto::slot;
use crate::value::{TAG_FUNC, Value};

/// Results wanted: all of them (`Call` c = 0).
pub const MULTI: i32 = -1;

#[repr(C)]
pub struct Ci {
    pub func: *mut Func,
    pub base: *mut Value,
    /// The frame's extent: base + registers.
    pub top: *mut Value,
    /// Where the frame resumes (saved when it calls or may raise).
    pub pc: *const Ins,
    pub k: *const Value,
    /// Where its results go: its callee slot.
    pub ret: *mut Value,
    pub want: i32,
    /// Variable arguments, just below `base`.
    pub nvar: u32,
    /// A call from Rust waits on this frame's return.
    pub boundary: bool,
}

impl Ci {
    pub fn base_level(ci: *mut Ci, stack: *mut Value) {
        // SAFETY: the first frame of the reservation.
        unsafe {
            ci.write(Ci {
                func: std::ptr::null_mut(),
                base: stack,
                top: stack,
                pc: std::ptr::null(),
                k: std::ptr::null(),
                ret: stack,
                want: MULTI,
                nvar: 0,
                boundary: false,
            })
        }
    }
}

/// Where the dispatch continues: the next instruction, the frame base and the constants.
pub type Next = (*const Ins, *mut Value, *const Value);

impl Vm {
    /// Lays out the frame of Lua function `f` called at `func` with `nargs` arguments: returns its
    /// base and its count of variable arguments. Errors when the stack is exhausted.
    #[inline(always)]
    pub(crate) fn lay_frame(&mut self, fun: &Fun, func: *mut Value, nargs: usize) -> Result<(*mut Value, usize), ()> {
        // SAFETY: the arguments are on the stack; the frame is checked against its end.
        unsafe {
            let args = func.add(1);
            let (base, nvar) = if fun.vararg && nargs > fun.params {
                let base = args.add(nargs);
                std::ptr::copy_nonoverlapping(args, base, fun.params);
                (base, nargs - fun.params)
            } else {
                for i in nargs..fun.params {
                    *args.add(i) = Value::NIL;
                }
                (args, 0)
            };
            if base.add(fun.regs) >= self.stack_end {
                self.err = self.error_at("stack overflow");
                return Err(());
            }
            Ok((base, nvar))
        }
    }

    /// Pushes the frame of Lua closure `fp` at `func` (`lay_frame`); the caller's resume point is
    /// saved first. Returns where the callee starts.
    #[inline(always)]
    pub(crate) fn push_lua(&mut self, fp: *mut Func, func: *mut Value, nargs: usize, want: i32, boundary: bool) -> Result<Next, ()> {
        // SAFETY: `fp` is a live Lua closure; the frame slot is checked against the reservation.
        unsafe {
            let fun = &*(*fp).fun;
            let (base, nvar) = self.lay_frame(fun, func, nargs)?;
            let ci = self.ci.add(1);
            if ci >= self.ci_end {
                self.err = self.error_at("stack overflow");
                return Err(());
            }
            let top = base.add(fun.regs);
            let pc = fun.code.as_ptr();
            ci.write(Ci { func: fp, base, top, pc, k: fun.k, ret: func, want, nvar: nvar as u32, boundary });
            self.ci = ci;
            self.hwm = self.hwm.max(top);
            Ok((pc, base, fun.k))
        }
    }

    /// Replaces the callable at `func` that is not a function by its `__call` metamethod, the
    /// original becoming the first argument; returns the new argument count.
    #[cold]
    pub(crate) fn call_meta(&mut self, func: *mut Value, nargs: usize) -> Result<usize, ()> {
        // SAFETY: the callee and its arguments are on the stack, with room above.
        unsafe {
            let f = *func;
            let h = self.metamethod(f, Name::Call);
            if !h.is(TAG_FUNC) {
                self.err = self.error_at(&format!("attempt to call a {} value{}", self.type_of(f), self.varinfo(slot::CALLEE)));
                return Err(());
            }
            std::ptr::copy(func, func.add(1), nargs + 1);
            *func = h;
            self.note_written(func.add(nargs + 2));
            Ok(nargs + 1)
        }
    }

    /// Calls native `f` at `func`; its results are at `func`, adjusted to `want` (or `mtop` set).
    #[inline(always)]
    pub(crate) fn call_native(&mut self, f: super::NativeFn, func: *mut Value, nargs: usize, want: i32) -> Result<(), ()> {
        // SAFETY: the callee and arguments are on the stack.
        unsafe {
            let args = func.add(1);
            // SAFETY: a frame's top is not below its base.
            self.free = args.add(nargs).max((*self.ci).top);
            let n = match f(self, Args { base: self.index_of(args), n: nargs }) {
                Ok(n) => n,
                Err(e) => {
                    self.err = e;
                    return Err(());
                }
            };
            self.adjust(func, n, want);
            Ok(())
        }
    }

    /// Results `n` at `dst` made `want` (nil-filled), or `mtop` set when all are wanted.
    #[inline(always)]
    pub(crate) fn adjust(&mut self, dst: *mut Value, n: usize, want: i32) {
        // SAFETY: the results' slots are on the stack, with room for `want`.
        unsafe {
            if want < 0 {
                self.mtop = dst.add(n);
            } else {
                for i in n..want as usize {
                    *dst.add(i) = Value::NIL;
                }
            }
        }
    }

    /// Calls the value at `func` with the `nargs` values above it, to completion: Ok(the result
    /// count; the results are at `func`) or Err(the error value). Frames above are unwound on error.
    pub(crate) fn call_slot(&mut self, func: *mut Value, mut nargs: usize) -> Result<usize, Value> {
        if self.nested >= MAX_NESTED {
            return Err(self.error_at("stack overflow (nested calls)"));
        }
        let (ci, free) = (self.ci, self.free);
        self.nested += 1;
        let r = self.call_slot_in(func, &mut nargs);
        self.nested -= 1;
        self.free = free;
        if r.is_err() {
            self.close_upvals(func);
            self.ci = ci;
        }
        r.map_err(|()| self.err)
    }

    /// Pushes a frame without a function, for Rust calling Lua or a native (`Vm::call`): its callee
    /// reads as called from Rust, so its errors get no position and it has no call site (`position`,
    /// `native_name`). Metamethods and Lua calls push none: their caller is the Lua code running.
    pub(crate) fn enter_rust_frame(&mut self) -> Result<(), Value> {
        // SAFETY: the running frame is live; the new one is checked against the frame reservation.
        unsafe {
            let ci = self.ci.add(1);
            if ci >= self.ci_end {
                return Err(self.error_at("stack overflow"));
            }
            let (base, top, ret) = ((*self.ci).base, (*self.ci).top, (*self.ci).ret);
            ci.write(Ci { func: std::ptr::null_mut(), base, top, pc: std::ptr::null(), k: std::ptr::null(), ret, want: MULTI, nvar: 0, boundary: false });
            self.ci = ci;
        }
        Ok(())
    }

    fn call_slot_in(&mut self, func: *mut Value, nargs: &mut usize) -> Result<usize, ()> {
        // SAFETY: the callee is on the stack.
        let f = unsafe { *func };
        if !f.is(TAG_FUNC) {
            *nargs = self.call_meta(func, *nargs)?;
            return self.call_slot_in(func, nargs);
        }
        let fp = f.as_ptr::<Func>();
        // SAFETY: a live function.
        if let Some(nf) = unsafe { (*fp).native } {
            self.call_native(nf, func, *nargs, MULTI)?;
            // SAFETY: `mtop` is at or above `func` after a call.
            return Ok(unsafe { self.mtop.offset_from(func) } as usize);
        }
        self.push_lua(fp, func, *nargs, MULTI, true)?;
        match execute(self) {
            Status::Done => Ok(self.nret),
            Status::Error => Err(()),
        }
    }

    /// The open upvalue of slot `v`, made if there is none.
    pub(crate) fn find_upval(&mut self, v: *mut Value) -> *mut UpVal {
        // SAFETY: open upvalues are live and point into the stack.
        let at = self.open.iter().rposition(|&u| unsafe { (*u).v } <= v);
        if let Some(i) = at {
            // SAFETY: as above.
            if unsafe { (*self.open[i]).v } == v {
                return self.open[i];
            }
        }
        let u = self.heap.upval(v);
        self.open.insert(at.map_or(0, |i| i + 1), u);
        u
    }

    /// Closes the open upvalues of slots at or above `level`.
    #[inline]
    pub(crate) fn close_upvals(&mut self, level: *mut Value) {
        // SAFETY: open upvalues are live; their slots are live until closed here.
        unsafe {
            while let Some(&u) = self.open.last() {
                if (*u).v < level {
                    break;
                }
                (*u).closed = *(*u).v;
                (*u).v = &raw mut (*u).closed;
                self.open.pop();
            }
        }
    }
}
