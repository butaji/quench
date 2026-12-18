//! Numeric and generic `for`. A numeric loop over integers precomputes its iteration count (Lua
//! 5.4's scheme): R[a] is the internal index, R[a+1] the remaining count, R[a+2] the step, R[a+3] the
//! control variable. When every index fits unboxed, the count is a raw word below 2^48 (a float bit
//! pattern, so the collector skips it) and the step an unboxed integer; otherwise the count and
//! step are boxed integers, which sends each step to the slow path.

use super::{after, handler, next, reg, set};
use crate::heap::func::BigInt;
use crate::vm::code::I;
use crate::value::Value;
use crate::vm::Vm;
use crate::vm::arith::{N, TWO_63, float_to_int, number};
use crate::vm::run::{Status, dispatch, resume};

/// The integer limit of a loop with integer step `s`; None: the loop runs zero times.
fn int_limit(lim: N, s: i64) -> Option<i64> {
    match lim {
        N::I(l) => Some(l),
        N::F(f) if f.is_nan() => None,
        N::F(f) => {
            let r = if s < 0 { f.ceil() } else { f.floor() };
            match float_to_int(r) {
                Some(l) => Some(l),
                None if r >= TWO_63 => (s > 0).then_some(i64::MAX),
                None => (s < 0).then_some(i64::MIN),
            }
        }
    }
}

impl Vm {
    fn for_error(&mut self, what: &str) -> Result<bool, ()> {
        self.err = self.error_at(&format!("'for' {what}"));
        Err(())
    }

    /// Lua's `luaG_forerror`: loop control value `v` (`what`) is not a number.
    fn for_type_error(&mut self, what: &str, v: Value) -> Result<bool, ()> {
        self.err = self.error_at(&format!("bad 'for' {what} (number expected, got {})", self.type_of(v)));
        Err(())
    }

    /// Prepares the loop at R[a]; Ok(whether it runs).
    #[cold]
    fn for_prep(&mut self, base: *mut Value, a: usize) -> Result<bool, ()> {
        let (init, limit, step) = (number(reg(base, a)), number(reg(base, a + 1)), number(reg(base, a + 2)));
        let Some(limit) = limit else { return self.for_type_error("limit", reg(base, a + 1)) };
        match (init, step) {
            (Some(N::I(i)), Some(N::I(s))) => self.int_prep(base, a, i, limit, s),
            (Some(i), Some(s)) => {
                let (i, l, s) = (i.float(), limit.float(), s.float());
                if s == 0.0 {
                    return self.for_error("step is zero");
                }
                for (r, v) in [(a, i), (a + 1, l), (a + 2, s), (a + 3, i)] {
                    set(base, r, Value::float(v));
                }
                Ok(if s > 0.0 { i <= l } else { i >= l })
            }
            (None, _) => self.for_type_error("initial value", reg(base, a)),
            (_, None) => self.for_type_error("step", reg(base, a + 2)),
        }
    }

    fn int_prep(&mut self, base: *mut Value, a: usize, i: i64, limit: N, s: i64) -> Result<bool, ()> {
        if s == 0 {
            return self.for_error("step is zero");
        }
        let Some(l) = int_limit(limit, s) else { return Ok(false) };
        if if s > 0 { i > l } else { i < l } {
            return Ok(false);
        }
        let count = if s > 0 { (l as u64).wrapping_sub(i as u64) / s as u64 } else { (i as u64).wrapping_sub(l as u64) / ((-(s + 1)) as u64 + 1) };
        let last = i128::from(i) + i128::from(count) * i128::from(s);
        let unboxed = Value::int_fits(i) && Value::int_fits(s) && i64::try_from(last).is_ok_and(Value::int_fits);
        let (c, st) = if unboxed { (Value(count), Value::int(s)) } else { (self.heap.bigint(count as i64), self.heap.bigint(s)) };
        let iv = self.heap.int(i);
        for (r, v) in [(a, iv), (a + 1, c), (a + 2, st), (a + 3, iv)] {
            set(base, r, v);
        }
        Ok(true)
    }

    /// A step of a loop off the fast path; Ok(whether it continues).
    #[cold]
    fn for_step(&mut self, base: *mut Value, a: usize) -> bool {
        let step = reg(base, a + 2);
        if step.is_float() {
            let (i, l, s) = (reg(base, a).as_float() + step.as_float(), reg(base, a + 1).as_float(), step.as_float());
            if !(if s > 0.0 { i <= l } else { i >= l }) {
                return false;
            }
            set(base, a, Value::float(i));
            set(base, a + 3, Value::float(i));
            return true;
        }
        // SAFETY: a boxed loop's count and step are big integers (`int_prep`).
        let (count, s) = unsafe { ((*reg(base, a + 1).as_ptr::<BigInt>()).v as u64, (*step.as_ptr::<BigInt>()).v) };
        if count == 0 {
            return false;
        }
        let Some(N::I(i)) = number(reg(base, a)) else { unreachable!("an integer loop's index") };
        let c = self.heap.bigint((count - 1) as i64);
        let v = self.heap.int(i.wrapping_add(s));
        set(base, a + 1, c);
        set(base, a, v);
        set(base, a + 3, v);
        true
    }
}

handler!(op_forprep, ForPrep, |vm, pc, base, i| {
    vm.save(after!(pc));
    match vm.for_prep(base, i.a()) {
        Ok(true) => next!(vm, pc, base),
        Ok(false) => dispatch!(vm, i.target(), base),
        Err(()) => return Status::Error,
    }
});

handler!(op_forloop, ForLoop, |vm, pc, base, i| {
    let a = i.a();
    let step = reg(base, a + 2);
    if step.is_int() {
        let count = reg(base, a + 1).0;
        if count == 0 {
            next!(vm, pc, base)
        }
        set(base, a + 1, Value(count - 1));
        let v = Value::int(reg(base, a).as_int() + step.as_int());
        set(base, a, v);
        set(base, a + 3, v);
        dispatch!(vm, i.target(), base)
    }
    #[cold]
    extern "rust-preserve-none" fn slow(vm: &mut Vm, pc: *const u64, base: *mut Value) -> Status {
        let i = I(pc);
        if vm.for_step(base, i.a()) {
            dispatch!(vm, i.target(), base)
        }
        next!(vm, pc, base)
    }
    become slow(vm, pc, base)
});

handler!(op_tforprep, TForPrep, |vm, pc, base, i| {
    dispatch!(vm, i.target(), base)
});

handler!(op_tforcall, TForCall, |vm, pc, base, i| {
    resume!(vm, vm.tfor_call(after!(pc), base, i.a(), i.c()))
});

handler!(op_tforloop, TForLoop, |vm, pc, base, i| {
    let v = reg(base, i.a() + 4);
    if !v.is_nil() {
        set(base, i.a() + 2, v);
        dispatch!(vm, i.target(), base)
    }
    next!(vm, pc, base)
});
