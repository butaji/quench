//! Frame data prims: nil runs, upvalues, closures and variable arguments.

use crate::vm::wire::{Out, encode};
use crate::value::{TAG_FUNC, Value};
use crate::vm::Vm;
use crate::vm::frame::closure;

impl Vm {
    /// A closure of the running function's nested prototype `n`, capturing its upvalues.
    pub(crate) extern "rust-preserve-none" fn make_closure(&mut self, base: *mut Value, n: usize) -> Value {
        // SAFETY: the running closure is live; its prototype has nested prototype `n`.
        unsafe {
            let parent = closure(base);
            let fun = (&(*(*parent).fun).protos)[n];
            let descs = &(*fun).upvals;
            let f = self.heap.func(fun, None, descs.len());
            for (i, d) in descs.iter().enumerate() {
                let u = if d.in_stack { self.find_upval(base.add(usize::from(d.index))) } else { (*parent).upval(usize::from(d.index)) };
                (*f).set_upval(i, u);
            }
            Value::ptr(TAG_FUNC, f)
        }
    }

    /// R[a], ... = the variable arguments: c - 1 of them, or all (c = 0, setting `mtop`).
    pub(crate) extern "rust-preserve-none" fn vararg_rt(&mut self, base: *mut Value, a: usize, c: usize, out: *mut Out<()>) -> u64 {
        encode(out, || -> Result<(), ()> {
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
        })
    }
}
