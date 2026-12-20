//! Call and return prims. A call is composition: a Lua callee's frame is pushed and its chain runs
//! to its return (`run`), a native runs as a Rust call, and either way the caller goes on after
//! it. The frame prims take the caller's position `next` and record it themselves.

use crate::heap::func::Func;
use crate::value::{TAG_FUNC, Value};
use crate::vm::Vm;
use crate::vm::wire::coded_prim;
use crate::vm::frame::{MULTI, Next};
use crate::vm::run::{Status, execute};

impl Vm {

    coded_prim! {
        /// Calls Lua closure `fp` at `func`; the caller resumes at `next`.
        #[inline(always)]
        fn call_lua => call_lua_typed(&mut self, next: *const u64, fp: *mut Func, func: *mut Value, nargs: usize, want: i64) -> Result<Next, ()> {
            self.save(next);
            self.push_lua(fp, func, nargs, want as i32)
        }
    }

    coded_prim! {
        /// Calls the value at `func` (from the frame at `base`, at `next`) to its return.
        fn invoke => invoke_typed(&mut self, next: *const u64, base: *mut Value, func: *mut Value, nargs: usize, want: i64) -> Result<(), ()> {
            self.save(next);
            // SAFETY: the callee is a register of the frame.
            let f = unsafe { *func };
            if !f.is(TAG_FUNC) {
                return self.invoke_meta(next, base, func, nargs, want);
            }
            let fp = f.as_ptr::<Func>();
            // SAFETY: a live function.
            match unsafe { (*fp).native() } {
                None => {
                    self.push_lua(fp, func, nargs, want as i32)?;
                    self.run_typed()
                }
                Some(nf) => {
                    self.call_native(nf, func, nargs, want as i32)?;
                    self.gc_point();
                    Ok(())
                }
            }
        }
    }

    #[cold]
    fn invoke_meta(&mut self, next: *const u64, base: *mut Value, func: *mut Value, nargs: usize, want: i64) -> Result<(), ()> {
        let n = self.call_meta(func, nargs)?;
        self.invoke_typed(next, base, func, n, want)
    }

    coded_prim! {
        /// Runs the chain of the frame just pushed to its return: a call's composition. Past the
        /// native stack's floor, the chain runs on the next segment.
        #[inline(always)]
        fn run => run_typed(&mut self) -> Result<(), ()> {
            let here = 0u8;
            let status = if (&raw const here as usize) < self.floor { self.run_on_segment() } else { execute(self) };
            match status {
                Status::Done => Ok(()),
                Status::Error => Err(()),
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn run_on_segment(&mut self) -> Status {
        if self.segment == self.segments.len() {
            self.segments.push(crate::vm::stack::Segment::new());
        }
        let (at, floor) = (self.segment, self.floor);
        self.segment += 1;
        self.floor = self.segments[at].floor();
        let mut status = Status::Error;
        let seg = self.segments[at];
        seg.run(&mut || status = execute(self));
        self.segment -= 1;
        self.floor = floor;
        status
    }

    coded_prim! {
        /// Returns `n` results at `src` from the running frame (whose base is `base`) to its caller's
        /// slots, the record popped.
        #[inline(always)]
        fn ret_frame => ret_frame_typed(&mut self, base: *mut Value, src: *const Value, n: usize) -> Result<(), ()> {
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
                Ok(())
            }
        }
    }

    coded_prim! {
        /// A tail call of the value at `func`: the running frame is replaced by the callee's. Where the
        /// chain continues, or None when a native's results returned (the frame has ended).
        fn tail => tail_typed(&mut self, next: *const u64, base: *mut Value, func: *mut Value, nargs: usize) -> Result<Option<Next>, ()> {
            self.save(next);
            // SAFETY: the callee is a register of the frame; the running frame is live.
            unsafe {
                let f = *func;
                if !f.is(TAG_FUNC) {
                    let n = self.call_meta(func, nargs)?;
                    return self.tail_typed(next, base, func, n);
                }
                let fp = f.as_ptr::<Func>();
                if let Some(nf) = (*fp).native() {
                    self.call_native(nf, func, nargs, MULTI)?;
                    let n = self.mtop.offset_from(func) as usize;
                    self.ret_frame_typed(base, func, n)?;
                    return Ok(None);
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
    }

    coded_prim! {
        /// The generic-for call: R[a+4], R[a+5], R[a+6] = R[a], R[a+1], R[a+2]; called with 2
        /// arguments for c results.
        #[inline(always)]
        fn tfor_call => tfor_call_typed(&mut self, next: *const u64, base: *mut Value, a: usize, c: usize) -> Result<(), ()> {
            // SAFETY: registers a..a+7 of the frame (the generic for's state and its call slots).
            let func = unsafe {
                let func = base.add(a + 4);
                std::ptr::copy_nonoverlapping(base.add(a), func, 3);
                func
            };
            self.invoke_typed(next, base, func, 2, c as i64)
        }
    }
}
