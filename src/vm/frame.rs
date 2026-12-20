//! Frames: a Lua call pushes a `Ci` (no Rust recursion); a call from Rust (`call_slot`: the API,
//! natives calling back, metamethods) pushes a boundary frame and runs a nested dispatch chain
//! until that frame returns. Results go to the callee's slot.
//!
//! Layout: the running closure is always the value just below the frame's base. A call without
//! variable arguments runs at its callee slot + 1; with them, the frame moves above them and the
//! closure is copied below the new base:
//!
//! ```text
//!   ret: f  arg1 .. argP  vararg1 .. varargN  f  [base] param1 .. paramP  registers...
//! ```

use super::fun::Fun;
use super::{Args, MAX_NESTED, Name, Vm};
use crate::heap::func::{Func, UpVal};
use crate::proto::slot;
use crate::value::{TAG_FUNC, Value};

/// Results wanted: all of them (`Call` c = 0).
pub const MULTI: i32 = -1;

#[repr(C)]
pub struct Ci {
    pub base: *mut Value,
    /// Where the frame resumes (saved when it calls or may raise).
    pub pc: *const u64,
    /// Where its results go: its callee slot.
    pub ret: *mut Value,
    /// Results wanted (`MULTI` or a count).
    pub want: i32,
    /// Variable arguments, below the closure's copy under `base`.
    pub nvar: u32,
}

impl Ci {
    pub(crate) fn base_level(ci: *mut Ci, stack: *mut Value) {
        // SAFETY: the VM reserves the first frame and stack before initializing it.
        unsafe { Self::base_level_unchecked(ci, stack) }
    }

    /// Initializes the base-level frame at raw VM pointers.
    ///
    /// # Safety
    /// `ci` must point to writable frame storage and `stack` to the start of its live reserved
    /// stack for the entire VM lifetime.
    pub unsafe fn base_level_unchecked(ci: *mut Ci, stack: *mut Value) {
        // SAFETY: the first frame of the reservation.
        unsafe { ci.write(Ci { base: stack, pc: std::ptr::null(), ret: stack, want: MULTI, nvar: 0 }) }
    }
}

/// The running closure of the frame at `base`.
#[inline(always)]
pub(crate) fn closure(base: *mut Value) -> *mut Func {
    // SAFETY: internal callers use a live frame base from the current VM.
    unsafe { closure_unchecked(base) }
}

/// The running closure of a frame at a raw stack base.
///
/// # Safety
/// `base` must point to the live base slot of a VM frame, with a live function Value immediately
/// before it.
pub unsafe fn closure_unchecked(base: *mut Value) -> *mut Func {
    // SAFETY: a Lua frame's closure is just below its base (see the layout).
    unsafe { (*base.sub(1)).as_ptr::<Func>() }
}

/// The prototype of the frame at `base`.
#[inline(always)]
pub(crate) fn fun<'a>(base: *mut Value) -> &'a Fun {
    // SAFETY: internal callers use a live frame base from the current VM.
    unsafe { fun_unchecked(base) }
}

/// The prototype of the frame at a raw stack base.
///
/// # Safety
/// `base` must point to the live base slot of a VM frame, with a live Lua closure immediately
/// before it. The returned reference cannot outlive that closure.
pub unsafe fn fun_unchecked<'a>(base: *mut Value) -> &'a Fun {
    // SAFETY: required by this function's contract.
    unsafe { &*(*closure_unchecked(base)).fun }
}

/// Where the dispatch continues: the next cell and the frame base.
pub type Next = (*const u64, *mut Value);

impl Vm {
    /// Lays out the frame of `fun` called at `func` with `nargs` arguments: its base and its count
    /// of variable arguments. Errors when the stack is exhausted.
    #[inline(always)]
    pub(crate) fn lay_frame(&mut self, fun: &Fun, func: *mut Value, nargs: usize) -> Result<(*mut Value, usize), ()> {
        // SAFETY: the arguments are on the stack; the frame is checked against its end.
        unsafe {
            let args = func.add(1);
            if nargs > fun.fixed {
                return self.lay_vararg(fun, func, nargs);
            }
            self.reach(args.add(fun.regs))?;
            for i in nargs..fun.params {
                *args.add(i) = Value::NIL;
            }
            Ok((args, 0))
        }
    }

    #[cold]
    #[inline(never)]
    fn lay_vararg(&mut self, fun: &Fun, func: *mut Value, nargs: usize) -> Result<(*mut Value, usize), ()> {
        // SAFETY: as `lay_frame`.
        unsafe {
            let base = func.add(nargs + 2);
            self.reach(base.add(fun.regs))?;
            *base.sub(1) = *func;
            std::ptr::copy_nonoverlapping(func.add(1), base, fun.params);
            Ok((base, nargs - fun.params))
        }
    }

    /// Makes the slots below `top` the frame's: the stack's written extent (`hwm`, which
    /// collection scrubs above the live extent) reaches it. Errors when the stack is exhausted.
    #[inline(always)]
    pub(crate) fn reach(&mut self, top: *mut Value) -> Result<(), ()> {
        if top > self.hwm { self.extend(top) } else { Ok(()) }
    }

    /// `reach` past the written extent: within the stack, it moves up to `top`.
    #[cold]
    #[inline(never)]
    fn extend(&mut self, top: *mut Value) -> Result<(), ()> {
        if top >= self.stack_end {
            self.err = self.error_at("stack overflow");
            return Err(());
        }
        self.hwm = top;
        Ok(())
    }

    /// Pushes the frame of Lua closure `fp` at `func` (`lay_frame`). Returns where it starts.
    #[inline(always)]
    pub(crate) fn push_lua(&mut self, fp: *mut Func, func: *mut Value, nargs: usize, want: i32) -> Result<Next, ()> {
        // SAFETY: `fp` is a live Lua closure; the frame slot is checked against the reservation.
        unsafe {
            let fun = &*(*fp).fun;
            let (base, nvar) = self.lay_frame(fun, func, nargs)?;
            Ok(self.enter_frame(fun.entry(), base, func, want, nvar))
        }
    }

    /// Makes a new frame above the running one the running frame, whose code starts at `pc` with
    /// its registers at `base` (reached); where it starts. The reservation holds every frame: a Lua
    /// frame's base is above its caller's (`FRAMES`).
    #[inline(always)]
    pub(crate) fn enter_frame(&mut self, pc: *const u64, base: *mut Value, func: *mut Value, want: i32, nvar: usize) -> Next {
        // SAFETY: the slot above the running frame is inside the reservation (`FRAMES`).
        unsafe {
            let ci = self.ci.add(1);
            ci.write(Ci { base, pc, ret: func, want, nvar: nvar as u32 });
            self.ci = ci;
        }
        self.calls += 1;
        (pc, base)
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
            self.free = args.add(nargs);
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

    /// The end of the running frame's registers (the stack's start at the base level; a Rust
    /// frame's base).
    pub(crate) fn frame_top(&self) -> *mut Value {
        // SAFETY: frames above the base level are Lua frames.
        unsafe {
            let base = (*self.ci).base;
            if self.ci == self.cis || (*self.ci).pc.is_null() { base } else { base.add(fun(base).regs) }
        }
    }

    /// Where a call made from Rust lays its callee: above the running frame's registers and above
    /// a running native's arguments.
    pub(crate) fn scratch(&self) -> *mut Value {
        self.frame_top().max(self.free)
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
        if self.nested == 0 {
            self.floor = super::stack::floor();
        }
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
    pub(crate) fn enter_rust_frame(&mut self) {
        // SAFETY: the running frame is live; the reservation holds the new one (`FRAMES`).
        unsafe {
            let ci = self.ci.add(1);
            let base = self.frame_top();
            ci.write(Ci { base, pc: std::ptr::null(), ret: base, want: MULTI, nvar: 0 });
            self.ci = ci;
        }
        self.calls += 1;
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
        if let Some(nf) = unsafe { (*fp).native() } {
            self.call_native(nf, func, *nargs, MULTI)?;
            // SAFETY: `mtop` is at or above `func` after a call.
            return Ok(unsafe { self.mtop.offset_from(func) } as usize);
        }
        self.push_lua(fp, func, *nargs, MULTI)?;
        self.run_typed()?;
        // SAFETY: `mtop` is at or above `func` after a return.
        Ok(unsafe { self.mtop.offset_from(func) } as usize)
    }

    /// The open upvalue of slot `v`, made if there is none.
    pub(crate) fn find_upval(&mut self, v: *mut Value) -> *mut UpVal {
        // SAFETY: open upvalues are live and point into the stack.
        let at = self.open.iter().rposition(|&u| unsafe { (*u).var() } <= v.cast_const());
        if let Some(i) = at {
            // SAFETY: as above.
            if unsafe { (*self.open[i]).var() } == v.cast_const() {
                return self.open[i];
            }
        }
        let u = self.heap.upval(v);
        self.open.insert(at.map_or(0, |i| i + 1), u);
        self.open_top = self.open_top.max(v.cast_const());
        u
    }

    /// Closes the open upvalues of slots at or above `level`.
    #[inline]
    pub(crate) extern "rust-preserve-none" fn close_upvals(&mut self, level: *mut Value) {
        // SAFETY: open upvalues are live; their slots are live until closed here.
        unsafe {
            while let Some(&u) = self.open.last() {
                if (*u).var() < level.cast_const() {
                    break;
                }
                (*u).close();
                self.open.pop();
            }
            self.open_top = self.open.last().map_or(std::ptr::null(), |&u| (*u).var());
        }
    }
}
