//! Arithmetic, bitwise and concatenation handlers. The fast path covers two unboxed integers with
//! an unboxed result, and two floats; everything else is `Vm::arith`.

use super::{handler, next, reg, set, step};
use crate::value::Value;
use crate::vm::Vm;
use crate::vm::arith::{Arith, float_arith};

/// `x op y` when both are unboxed integers giving an unboxed integer, or both floats.
#[inline(always)]
fn fast(op: Arith, x: Value, y: Value) -> Option<Value> {
    use Arith::*;
    if Value::both_int(x, y) {
        let (a, b) = (x.as_int(), y.as_int());
        let r = match op {
            Add | Sub => return Value::add_ints(x, y, op == Sub),
            Mul => a.checked_mul(b)?,
            Mod if b != 0 => {
                let r = a % b;
                if r != 0 && (r ^ b) < 0 { r + b } else { r }
            }
            BAnd => a & b,
            BOr => a | b,
            BXor => a ^ b,
            Div => return Some(Value::float(a as f64 / b as f64)),
            _ => return None,
        };
        return Value::int_fits(r).then(|| Value::int(r));
    }
    // Float `%` and `^` call libm: they stay off the frameless fast path.
    if x.is_float() && y.is_float() && matches!(op, Add | Sub | Mul | Div | IDiv) {
        return Some(Value::float(float_arith(op, x.as_float(), y.as_float())));
    }
    None
}

impl Vm {
    fn arith_into(&mut self, base: *mut Value, a: usize, op: Arith, x: Value, y: Value) -> Result<(), ()> {
        let v = self.arith(op, x, y)?;
        set(base, a, v);
        Ok(())
    }
}

/// A binary handler: R[a] = R[b] op (operand c, read by `$rhs`).
macro_rules! binary {
    ($name:ident, $opc:ident, $op:expr, |$base:ident, $i:ident| $rhs:expr) => {
        handler!($name, $opc, |vm, pc, $base, $i| {
            match fast($op, reg($base, $i.b()), $rhs) {
                Some(v) => set($base, $i.a(), v),
                None => step!(vm, pc, $base, $i => vm.arith_into($base, $i.a(), $op, reg($base, $i.b()), $rhs)),
            }
            next!(vm, pc, $base)
        });
    };
}

binary!(op_add, Add, Arith::Add, |base, i| reg(base, i.c()));
binary!(op_sub, Sub, Arith::Sub, |base, i| reg(base, i.c()));
binary!(op_mul, Mul, Arith::Mul, |base, i| reg(base, i.c()));
binary!(op_div, Div, Arith::Div, |base, i| reg(base, i.c()));
binary!(op_idiv, IDiv, Arith::IDiv, |base, i| reg(base, i.c()));
binary!(op_mod, Mod, Arith::Mod, |base, i| reg(base, i.c()));
binary!(op_pow, Pow, Arith::Pow, |base, i| reg(base, i.c()));
binary!(op_band, BAnd, Arith::BAnd, |base, i| reg(base, i.c()));
binary!(op_bor, BOr, Arith::BOr, |base, i| reg(base, i.c()));
binary!(op_bxor, BXor, Arith::BXor, |base, i| reg(base, i.c()));
binary!(op_shl, Shl, Arith::Shl, |base, i| reg(base, i.c()));
binary!(op_shr, Shr, Arith::Shr, |base, i| reg(base, i.c()));
binary!(op_addi, AddI, Arith::Add, |base, i| Value::int(i.sc()));
binary!(op_addk, AddK, Arith::Add, |base, i| i.konst(OP));
binary!(op_subk, SubK, Arith::Sub, |base, i| i.konst(OP));
binary!(op_mulk, MulK, Arith::Mul, |base, i| i.konst(OP));
binary!(op_modk, ModK, Arith::Mod, |base, i| i.konst(OP));

handler!(op_unm, Unm, |vm, pc, base, i| {
    let x = reg(base, i.b());
    if x.is_int() && x.as_int() != crate::value::INT_MIN {
        set(base, i.a(), Value::int(-x.as_int()));
    } else if x.is_float() {
        set(base, i.a(), Value::float(-x.as_float()));
    } else {
        step!(vm, pc, base, i => vm.arith_into(base, i.a(), Arith::Unm, reg(base, i.b()), reg(base, i.b())))
    }
    next!(vm, pc, base)
});

handler!(op_bnot, BNot, |vm, pc, base, i| {
    let x = reg(base, i.b());
    if x.is_int() {
        set(base, i.a(), Value::int(!x.as_int()));
        next!(vm, pc, base)
    }
    step!(vm, pc, base, i => vm.arith_into(base, i.a(), Arith::BNot, reg(base, i.b()), reg(base, i.b())))
});

impl Vm {
    fn concat_into(&mut self, base: *mut Value, a: usize, b: usize, c: usize) -> Result<(), ()> {
        // SAFETY: registers b..=c of the frame.
        let vs = unsafe { std::slice::from_raw_parts(base.add(b), c + 1 - b) };
        let v = self.concat(vs)?;
        set(base, a, v);
        self.gc_point();
        Ok(())
    }
}

handler!(op_concat, Concat, |vm, pc, base, i| {
    step!(vm, pc, base, i => vm.concat_into(base, i.a(), i.b(), i.c()))
});
