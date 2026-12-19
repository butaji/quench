//! Lua 5.4 number semantics: integer and float arithmetic, string coercion, exact mixed
//! comparisons, and the metamethod fallbacks of arithmetic, comparison and concatenation.

use crate::vm::wire::{Out, encode};
use crate::proto::slot;
use super::{Name, Vm};
use crate::heap::func::BigInt;
use crate::heap::str::Str;
use crate::num::{self, Num, TWO_63};
use crate::value::{TAG_BIGINT, TAG_STR, TAG_TABLE, Value};

// A word, not a byte: LLVM passes a narrow integer argument of a preserve-none function in its own
// registers (dil, ...), not in the word sequence the clif calls (src/clif/call.rs) assume.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u64)]
pub enum Arith {
    Add,
    Sub,
    Mul,
    Mod,
    Pow,
    Div,
    IDiv,
    BAnd,
    BOr,
    BXor,
    Shl,
    Shr,
    AShr,
    UShr,
    Unm,
    BNot,
}

impl Arith {
    fn event(self) -> Name {
        use Arith::*;
        match self {
            Add => Name::Add,
            Sub => Name::Sub,
            Mul => Name::Mul,
            Mod => Name::Mod,
            Pow => Name::Pow,
            Div => Name::Div,
            IDiv => Name::IDiv,
            BAnd => Name::BAnd,
            BOr => Name::BOr,
            BXor => Name::BXor,
            Shl => Name::Shl,
            Shr | AShr | UShr => Name::Shr,
            Unm => Name::Unm,
            BNot => Name::BNot,
        }
    }
    fn bitwise(self) -> bool {
        matches!(self, Arith::BAnd | Arith::BOr | Arith::BXor | Arith::Shl | Arith::Shr | Arith::AShr | Arith::UShr | Arith::BNot)
    }
    /// Whether two integers give a float (`/` and `^`).
    fn float_only(self) -> bool {
        matches!(self, Arith::Div | Arith::Pow)
    }
}

/// A number: Lua's two subtypes.
#[derive(Clone, Copy, Debug)]
pub enum N {
    I(i64),
    F(f64),
}

/// Integers of magnitude below 2^53 convert to floats exactly.
const FLOAT_EXACT: i64 = 1 << f64::MANTISSA_DIGITS;
/// Bits of an integer, the bound of shift distances.
const INT_BITS: i64 = i64::BITS as i64;

/// `f` as an integer, when it has an exact integer value.
pub fn float_to_int(f: f64) -> Option<i64> {
    (f.floor() == f && (-TWO_63..TWO_63).contains(&f)).then_some(f as i64)
}

fn float_to_int_rounded(f: f64) -> Option<i64> {
    (-TWO_63..TWO_63).contains(&f).then_some(f as i64)
}

/// The number of `v` without coercion.
#[inline]
pub fn number(v: Value) -> Option<N> {
    if v.is_int() {
        Some(N::I(v.as_int()))
    } else if v.is_float() {
        Some(N::F(v.as_float()))
    } else if v.is(TAG_BIGINT) {
        // SAFETY: a big integer value references a live big integer.
        Some(N::I(unsafe { (*v.as_ptr::<BigInt>()).v }))
    } else {
        None
    }
}

/// The number of `v`, strings converted (arithmetic's coercion).
pub fn to_number(v: Value) -> Option<N> {
    number(v).or_else(|| {
        if !v.is(TAG_STR) {
            return None;
        }
        // SAFETY: `v` is a string value, so its pointer is a live string.
        match num::parse(unsafe { Str::bytes(v.as_ptr()) })? {
            Num::Int(i) => Some(N::I(i)),
            Num::Float(f) => Some(N::F(f)),
        }
    })
}

/// The integer of `v` (bitwise operands): integers, integral floats and such strings.
pub fn to_int(v: Value) -> Option<i64> {
    match to_number(v)? {
        N::I(i) => Some(i),
        N::F(f) => float_to_int(f),
    }
}

impl N {
    pub fn float(self) -> f64 {
        match self {
            N::I(i) => i as f64,
            N::F(f) => f,
        }
    }
}

fn shift_left(x: i64, y: i64) -> i64 {
    if y <= -INT_BITS || y >= INT_BITS {
        0
    } else if y >= 0 {
        ((x as u64) << y) as i64
    } else {
        ((x as u64) >> -y) as i64
    }
}

/// An integer operation; Err: the message of a division by zero.
pub fn int_arith(op: Arith, a: i64, b: i64) -> Result<i64, &'static str> {
    use Arith::*;
    Ok(match op {
        Add => a.wrapping_add(b),
        Sub => a.wrapping_sub(b),
        Mul => a.wrapping_mul(b),
        Mod if b == 0 => return Err("attempt to perform 'n%0'"),
        Mod => {
            let r = a.wrapping_rem(b);
            if r != 0 && (r ^ b) < 0 { r + b } else { r }
        }
        IDiv if b == 0 => return Err("attempt to perform 'n//0'"),
        IDiv => {
            let q = a.wrapping_div(b);
            if a.wrapping_rem(b) != 0 && (a ^ b) < 0 { q - 1 } else { q }
        }
        BAnd => a & b,
        BOr => a | b,
        BXor => a ^ b,
        Shl => shift_left(a, b),
        Shr => shift_left(a, b.wrapping_neg()),
        AShr => ((a as i32) >> ((b as u32) & 31)) as i64,
        UShr => ((a as u32) >> ((b as u32) & 31)) as i64,
        Unm => a.wrapping_neg(),
        BNot => !a,
        Div | Pow => unreachable!("float operations"),
    })
}

#[inline(always)]
pub fn float_arith(op: Arith, a: f64, b: f64) -> f64 {
    use Arith::*;
    match op {
        Add => a + b,
        Sub => a - b,
        Mul => a * b,
        Div => a / b,
        Pow => a.powf(b),
        IDiv => (a / b).floor(),
        Mod => {
            let m = a % b;
            if if m > 0.0 { b < 0.0 } else { m < 0.0 && b != m } { m + b } else { m }
        }
        Unm => -a,
        _ => unreachable!("integer operations"),
    }
}

impl Vm {
    /// `a op b` with every fallback: coercion, metamethods, errors.
    #[cold]
    pub(crate) extern "rust-preserve-none" fn arith(&mut self, op: Arith, a: Value, b: Value, out: *mut Out<Value>) -> u64 {
        encode(out, || -> Result<Value, ()> {
            if op == Arith::Add && (a.is(TAG_STR) || b.is(TAG_STR)) {
                let h = Some(self.metamethod(a, Name::Add)).filter(|h| !h.is_nil()).unwrap_or_else(|| self.metamethod(b, Name::Add));
                if !h.is_nil() {
                    return self.call_mm(h, &[a, b]);
                }
            }
            if op.bitwise() {
                if let (Some(x), Some(y)) = (to_int(a), to_int(b)) {
                    return Ok(self.heap.int(int_arith(op, x, y).expect("bitwise operations do not fail")));
                }
            } else if let (Some(x), Some(y)) = (to_number(a), to_number(b)) {
                return match (x, y) {
                    (N::I(x), N::I(y)) if !op.float_only() => match int_arith(op, x, y) {
                        Ok(r) => Ok(self.heap.int(r)),
                        Err(m) => {
                            self.err = self.error_at(m);
                            Err(())
                        }
                    },
                    _ => Ok(Value::float(float_arith(op, x.float(), y.float()))),
                };
            }
            let h = Some(self.metamethod(a, op.event())).filter(|h| !h.is_nil()).unwrap_or_else(|| self.metamethod(b, op.event()));
            if !h.is_nil() {
                return self.call_mm(h, &[a, b]);
            }
            self.err = self.arith_error(op, a, b);
            Err(())
        })
    }

    fn arith_error(&mut self, op: Arith, a: Value, b: Value) -> Value {
        if !op.bitwise() && (a.is(TAG_STR) || b.is(TAG_STR)) {
            // The string library's arithmetic metamethods raise this for a string that is not a number.
            // SAFETY: names are live strings.
            let event = unsafe { Str::bytes(self.name(op.event())) };
            let verb = String::from_utf8_lossy(event.strip_prefix(b"__").unwrap_or(event));
            return self.error_at(&format!("attempt to {verb} a '{}' with a '{}'", self.type_of(a), self.type_of(b)));
        }
        let (bad, operand) = if to_number(a).is_some() { (b, slot::SECOND) } else { (a, slot::OBJECT) };
        if op.bitwise() && to_number(a).is_some() && to_number(b).is_some() {
            return self.error_at("number has no integer representation");
        }
        let what = if op.bitwise() { "perform bitwise operation on" } else { "perform arithmetic on" };
        self.error_at(&format!("attempt to {what} a {} value{}", self.type_of(bad), self.varinfo(operand)))
    }

    /// JS `ToInt32` for non-integer values (`Float`, booleans, `nil`, strings).
    #[cold]
    pub(crate) extern "rust-preserve-none" fn js_to_i32(&mut self, v: Value, out: *mut Out<Value>) -> u64 {
        encode(out, || -> Result<Value, ()> {
            let i = if v.is_float() {
                let f = v.as_float();
                if !f.is_finite() || f == 0.0 { 0 } else { (f.trunc().rem_euclid(4294967296.0) as u32) as i32 as i64 }
            } else if v == Value::TRUE {
                1
            } else {
                0
            };
            Ok(Value::int(i))
        })
    }
}

pub fn eq_num(a: N, b: N) -> bool {
    match (a, b) {
        (N::I(x), N::I(y)) => x == y,
        (N::F(x), N::F(y)) => x == y,
        (N::I(i), N::F(f)) | (N::F(f), N::I(i)) => float_to_int(f) == Some(i),
    }
}

pub fn lt_num(a: N, b: N) -> bool {
    match (a, b) {
        (N::I(x), N::I(y)) => x < y,
        (N::F(x), N::F(y)) => x < y,
        (N::I(i), N::F(f)) if i.unsigned_abs() < FLOAT_EXACT as u64 => (i as f64) < f,
        (N::I(i), N::F(f)) => float_to_int_rounded(f.ceil()).map_or(f > 0.0, |c| i < c),
        (N::F(f), N::I(i)) if i.unsigned_abs() < FLOAT_EXACT as u64 => f < i as f64,
        (N::F(f), N::I(i)) => float_to_int_rounded(f.floor()).map_or(f < 0.0, |c| c < i),
    }
}

pub fn le_num(a: N, b: N) -> bool {
    match (a, b) {
        (N::I(x), N::I(y)) => x <= y,
        (N::F(x), N::F(y)) => x <= y,
        (N::I(i), N::F(f)) if i.unsigned_abs() < FLOAT_EXACT as u64 => (i as f64) <= f,
        (N::I(i), N::F(f)) => float_to_int_rounded(f.floor()).map_or(f > 0.0, |c| i <= c),
        (N::F(f), N::I(i)) if i.unsigned_abs() < FLOAT_EXACT as u64 => f <= i as f64,
        (N::F(f), N::I(i)) => float_to_int_rounded(f.ceil()).map_or(f < 0.0, |c| c <= i),
    }
}

/// Primitive equality (`rawequal`).
pub fn raw_eq(a: Value, b: Value) -> bool {
    if a.0 == b.0 {
        return !(a.is_float() && a.as_float().is_nan());
    }
    match (number(a), number(b)) {
        (Some(x), Some(y)) => eq_num(x, y),
        _ => false,
    }
}

/// Comparison kinds of the ordered metamethods.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u64)]
pub enum Order {
    Lt,
    Le,
}

impl Vm {
    /// `a == b` with `__eq`.
    #[cold]
    pub(crate) extern "rust-preserve-none" fn equal(&mut self, a: Value, b: Value, out: *mut Out<bool>) -> u64 {
        encode(out, || -> Result<bool, ()> {
            if raw_eq(a, b) {
                return Ok(true);
            }
            if !(a.is(TAG_TABLE) && b.is(TAG_TABLE)) {
                return Ok(false);
            }
            let h = Some(self.metamethod(a, Name::Eq)).filter(|h| !h.is_nil()).unwrap_or_else(|| self.metamethod(b, Name::Eq));
            if h.is_nil() {
                return Ok(false);
            }
            Ok(self.call_mm(h, &[a, b])?.truthy())
        })
    }

    /// `a < b` or `a <= b` with `__lt`/`__le`.
    #[cold]
    pub(crate) extern "rust-preserve-none" fn order(&mut self, ord: Order, a: Value, b: Value, out: *mut Out<bool>) -> u64 {
        encode(out, || -> Result<bool, ()> {
            if let (Some(x), Some(y)) = (number(a), number(b)) {
                return Ok(if ord == Order::Lt { lt_num(x, y) } else { le_num(x, y) });
            }
            if a.is(TAG_STR) && b.is(TAG_STR) {
                // SAFETY: `a` and `b` are string values, so their pointers are live strings.
                let (x, y) = unsafe { (Str::bytes(a.as_ptr()), Str::bytes(b.as_ptr())) };
                return Ok(if ord == Order::Lt { x < y } else { x <= y });
            }
            let ev = if ord == Order::Lt { Name::Lt } else { Name::Le };
            let h = Some(self.metamethod(a, ev)).filter(|h| !h.is_nil()).unwrap_or_else(|| self.metamethod(b, ev));
            if !h.is_nil() {
                return Ok(self.call_mm(h, &[a, b])?.truthy());
            }
            let (ta, tb) = (self.type_of(a), self.type_of(b));
            self.err = if ta == tb { self.error_at(&format!("attempt to compare two {ta} values")) } else { self.error_at(&format!("attempt to compare {ta} with {tb}")) };
            Err(())
        })
    }

    /// Appends the text of string or number `v` (concatenation's coercion); false for others.
    pub(crate) fn append_text(v: Value, out: &mut Vec<u8>) -> bool {
        if v.is(TAG_STR) {
            // SAFETY: `v` is a string value, so its pointer is a live string.
            out.extend_from_slice(unsafe { Str::bytes(v.as_ptr()) });
            return true;
        }
        match number(v) {
            Some(N::I(i)) => num::fmt_int(i, out),
            Some(N::F(f)) => num::fmt_float(f, out),
            None => return false,
        }
        true
    }

    /// `vs[0] .. vs[1] .. ...` (right to left, `__concat` where the operands are not text).
    #[cold]
    pub(crate) fn concat(&mut self, vs: &[Value]) -> Result<Value, ()> {
        let mut buf = Vec::new();
        if vs.iter().all(|&v| Self::append_text(v, &mut buf)) {
            return Ok(self.heap.str_value(&buf));
        }
        let mut acc = *vs.last().expect("concat of at least one value");
        for &v in vs[..vs.len() - 1].iter().rev() {
            buf.clear();
            acc = if Self::append_text(v, &mut buf) && Self::append_text(acc, &mut buf) {
                self.heap.str_value(&buf)
            } else {
                let h = Some(self.metamethod(v, Name::Concat)).filter(|h| !h.is_nil()).unwrap_or_else(|| self.metamethod(acc, Name::Concat));
                if h.is_nil() {
                    let bad = if v.is(TAG_STR) || number(v).is_some() { acc } else { v };
                    self.err = self.error_at(&format!("attempt to concatenate a {} value", self.type_of(bad)));
                    return Err(());
                }
                self.call_mm(h, &[v, acc])?
            };
        }
        Ok(acc)
    }
}
