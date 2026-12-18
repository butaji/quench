//! The primitive blocks: the cell-level leaves every instruction Block is composed of (`(prim
//! NAME DST SRC...)`, lowered from source-level Blocks by the qc compiler). Each is a guard or an
//! action over operand values that stays in registers; a guard's failure (`None` / `false`) takes
//! the composing block's other branch, which ends in the exact runtime fallback (`(prim rt ...)`:
//! `Vm::arith`, `Vm::index`, metamethods). `PRIMS` lists each leaf once with its fast-path cost in
//! Ir, the numbers a composition's cost is summed from (read off the x86-64 fast paths).

use crate::heap::shape::NO_SLOT;
use crate::heap::table::Table;
use crate::value::{CANON_NAN, TAG_STR, TAG_TABLE, Value};
use crate::vm::Vm;
use crate::vm::arith::{Arith, Order, float_arith};
use crate::vm::site::{DICT_ENTRY, Site};

macro_rules! prims {
    ($($(#[doc = $doc:literal])* $name:ident = $cost:literal),* $(,)?) => {
        /// The primitive blocks, by name.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Prim { $($(#[doc = $doc])* $name),* }
        /// Each primitive's name and fast-path cost (Ir), by `Prim`.
        pub const PRIMS: &[(&str, u32)] = &[$((stringify!($name), $cost)),*];
    };
}

prims! {
    /// Read a register (an inline constant: 1).
    Reg = 2,
    /// Write a register.
    SetReg = 2,
    /// Read the cell's signed immediate.
    Imm = 2,
    /// Integer or float arithmetic on two numbers of one kind (`arith`), with its tag guard.
    Arith = 10,
    /// `==` without metamethods (`eq`).
    Eq = 5,
    /// `<` / `<=` on numbers (`order`).
    Order = 6,
    /// Shape-cached string-key read (`field_get`).
    FieldGet = 7,
    /// Shape-cached string-key write or transition (`field_set`).
    FieldSet = 8,
    /// Array-part read (`index_get`).
    IndexGet = 7,
    /// Array-part write (`index_set`).
    IndexSet = 9,
    /// Choose the cell's target or the next cell by a test.
    Branch = 3,
    /// Continue at a cell: pc step, handler load, indirect jump.
    Next = 3,
    /// Push a Lua frame for a callee.
    PushFrame = 25,
    /// Pop the running frame, moving its results.
    PopFrame = 20,
    /// Call a native function.
    Native = 15,
}

/// `x op y` when both are unboxed integers giving an unboxed integer, or both floats.
#[inline(always)]
pub(crate) fn arith(op: Arith, x: Value, y: Value) -> Option<Value> {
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

/// Equality decided without metamethods or number conversion, when it can be.
#[inline(always)]
pub(crate) fn eq(x: Value, y: Value) -> Option<bool> {
    if x.0 == y.0 {
        Some(x.0 != CANON_NAN)
    } else if Value::both_int(x, y) || x.is(TAG_STR) || y.is(TAG_STR) {
        Some(false)
    } else {
        None
    }
}

#[inline(always)]
pub(crate) fn order(ord: Order, x: Value, y: Value) -> Option<bool> {
    let lt = ord == Order::Lt;
    if Value::both_int(x, y) {
        let (a, b) = (x.as_int(), y.as_int());
        Some(if lt { a < b } else { a <= b })
    } else if (x.is_float() || x.is_int()) && (y.is_float() || y.is_int()) {
        // An unboxed integer converts to a float exactly (48 bits).
        let f = |v: Value| if v.is_int() { v.as_int() as f64 } else { v.as_float() };
        let (a, b) = (f(x), f(y));
        Some(if lt { a < b } else { a <= b })
    } else {
        None
    }
}

/// The cached answer of `t.k` at site `s` (see `site.rs`), if the cache holds it.
#[inline(always)]
pub(crate) fn field_get(t: Value, s: *const Site) -> Option<Value> {
    if !t.is(TAG_TABLE) {
        return None;
    }
    // SAFETY: a table value references a live table; a filled site's slots are slots of its shapes.
    unsafe {
        let tp = t.as_ptr::<Table>();
        if (*tp).shape != (*s).shape {
            return dict_entry(&*tp, s).map(|e| *e);
        }
        let slot = (*s).slot;
        if slot != NO_SLOT {
            let v = *(*tp).slots.as_ptr().add(slot as usize);
            if !v.is_nil() {
                return Some(v);
            }
        }
        let m = (*tp).meta;
        if m.is_null() {
            return Some(Value::NIL);
        }
        let hit = (*m).shape == (*s).mshape && (*s).valid && *(*m).slots.as_ptr().add((*s).mslot as usize) == (*s).holder;
        hit.then(|| (*s).value)
    }
}

/// The dictionary entry's value slot site `s` caches for table `t`, while it still holds the key
/// with a non-nil value.
#[inline(always)]
fn dict_entry(t: &Table, s: *const Site) -> Option<*mut Value> {
    // SAFETY: `s` is a live site; the entry index is checked against the hash part.
    unsafe {
        if (*s).shape != DICT_ENTRY {
            return None;
        }
        let e = t.hash.ents.get((*s).slot as usize)?;
        (e.0 == (*s).holder && !e.1.is_nil()).then(|| (&raw const e.1).cast_mut())
    }
}

/// Stores `t.k = v` through site `s` if the cache covers it; returns whether it did.
#[inline(always)]
pub(crate) fn field_set(vm: &mut Vm, t: Value, s: *const Site, v: Value) -> bool {
    if !t.is(TAG_TABLE) {
        return false;
    }
    // SAFETY: as `cached_get`; a transition's slot is the next one.
    unsafe {
        let tp = &mut *t.as_ptr::<Table>();
        if tp.watched {
            return false;
        }
        if tp.shape != (*s).shape {
            return match dict_entry(tp, s) {
                Some(e) if !v.is_nil() => {
                    *e = v;
                    true
                }
                _ => false,
            };
        }
        let meta_ok = tp.meta.is_null() || (*tp.meta).shape == (*s).mshape;
        if (*s).next.is_null() {
            let slot = tp.slots.as_mut_ptr().add((*s).slot as usize);
            if !meta_ok && (*slot).is_nil() {
                return false;
            }
            *slot = v;
        } else {
            if !meta_ok {
                return false;
            }
            let cap = tp.slots.capacity();
            tp.slots.push(v);
            vm.heap.bytes += (tp.slots.capacity() - cap) * size_of::<Value>();
            tp.shape = (*s).next;
        }
        true
    }
}

/// The array element `t[i]`, when `t` is a table and the element a non-nil array item.
#[inline(always)]
pub(crate) fn index_get(t: Value, i: Value) -> Option<Value> {
    if !(t.is(TAG_TABLE) && i.is_int()) {
        return None;
    }
    // SAFETY: a table value references a live table.
    let arr = unsafe { &(*t.as_ptr::<Table>()).arr };
    arr.get((i.as_int() as usize).wrapping_sub(1)).copied().filter(|v| !v.is_nil())
}

/// `t[i] = v` for an integer `i` straight into a table without a metatable.
#[inline(always)]
pub(crate) fn index_set(vm: &mut Vm, t: Value, i: Value, v: Value) -> bool {
    if !(t.is(TAG_TABLE) && i.is_int() && !v.is_nil()) {
        return false;
    }
    // SAFETY: a table value references a live table.
    let tp = unsafe { &mut *t.as_ptr::<Table>() };
    if !tp.meta.is_null() {
        return false;
    }
    let at = (i.as_int() as usize).wrapping_sub(1);
    if at < tp.arr.len() {
        // SAFETY: in bounds.
        unsafe { *tp.arr.as_mut_ptr().add(at) = v };
        return true;
    }
    vm.heap.bytes += tp.set_int(i.as_int(), v);
    true
}

