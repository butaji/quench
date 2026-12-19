//! Frame data prims: nil runs, upvalues, closures and variable arguments.

use crate::value::{TAG_FUNC, Value};
use crate::vm::Vm;
use crate::vm::frame::closure;

/// R[a ..= a+n] = nil.
#[inline(always)]
pub(crate) fn nil_fill(base: *mut Value, a: usize, n: usize) {
    for r in a..=a + n {
        // SAFETY: the compiler names only registers of the frame.
        unsafe { *base.add(r) = Value::NIL };
    }
}

/// Upvalue `n` of the closure running at `base`.
#[inline(always)]
fn upval(base: *mut Value, n: usize) -> *mut Value {
    // SAFETY: the running closure has the upvalues its code names.
    unsafe { (*(*closure(base)).upval(n)).v }
}

#[inline(always)]
pub(crate) fn upval_get(base: *mut Value, n: usize) -> Value {
    // SAFETY: an upvalue's variable is live.
    unsafe { *upval(base, n) }
}

#[inline(always)]
pub(crate) fn upval_set(base: *mut Value, n: usize, v: Value) {
    // SAFETY: as `upval_get`.
    unsafe { *upval(base, n) = v }
}

impl Vm {
    /// A closure of the running function's nested prototype `n`, capturing its upvalues.
    pub(crate) fn make_closure(&mut self, base: *mut Value, n: usize) -> Value {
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

    /// R[a], ... = the variable arguments: c - 1 of them, or all (c = 0, setting `mtop`).
    pub(crate) fn vararg(&mut self, base: *mut Value, a: usize, c: usize) -> Result<(), ()> {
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
