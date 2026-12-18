//! The hot builtins' steady cases as staged rows: string and array `length`,
//! `Array.prototype.push` and `pop` of a dense array,
//! and `Number.isInteger`. The interpreter runs each on `Concrete` (`concrete_*`), a
//! specializer emits it. A row leaves at its `miss` for any case the builtin's own steps
//! decide: a rope, a non-int32 index, a hole, a frozen or shared backing.
//!
//! A row reads only what its caller proved once: the array backing (`elements::array_backing`) and the
//! prototype chain holding no index, which is a dependency, not a per-call test.

use super::elements::{
    Backing, append_at_end, array_backing, from_values, other, recount, resizable_backing,
};
use crate::heap::{ELEMENT_RUN_LEN_OFFSET, ELEMENT_RUN_OTHERS_OFFSET};
use super::math::FloatUnary;
use super::numeric::{Domain, NumericStage};
use super::region::Region;
use super::{Concrete, Stage};
use crate::Value;
use crate::vm::operations::{NumberArithmetic, NumberRelation};
use crate::staged::ArenaStage;

/// The largest length a Number holds as an int32 (`Value::length`).
const INT32_MAX: u64 = i32::MAX as u64;

/// The longest length a push grows within int32 (`Value::length`).
const PUSH_FROM_MAX: u64 = INT32_MAX - 1;

/// `push(value)` of the dense array `backing`, whose elements have room for `room` values,
/// where OrdinarySet of the index at its length is a plain append: the new `length`, as a
/// value word. `None` (leaving at `miss`, before any write) for a shared, sealed or extended
/// backing, a full one or one at the last int32 length, which the generic steps grow or
/// refuse. The caller proves the prototype chain holds no index (`Vm::chain_holds_no_index`),
/// a dependency, and that the store of `value` passes the write barrier unlogged.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn array_push_one<S: ArenaStage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    room: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let backing = resizable_backing(stage, backing, miss)?;
    let past = stage.ugt_imm(backing.length, PUSH_FROM_MAX);
    let within = stage.not(past);
    stage.guard(within, miss)?;
    let flagged = stage.load_u32(
        Region::Elements.mutable(), backing.values, from_values(ELEMENT_RUN_LEN_OFFSET),
    );
    let grown = append_at_end(
        stage,
        backing.values,
        backing.length,
        flagged,
        room,
        value,
        miss,
    )?;
    Some(super::value::int_word(stage, grown))
}

/// Continues where the value word `value` holds no heap reference, so a store of it passes
/// the write barrier unlogged; `None` (leaving at `miss`) for a reference, whose store the
/// heap logs (`Heap::record_array_store_mut`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn unreferenced<S: Stage>(stage: &mut S, value: S::Word, miss: S::Miss) -> Option<()> {
    let reference = super::value::is_kind(stage, value, super::value::Kind::Heap);
    let plain = stage.not(reference);
    stage.guard(plain, miss)
}

/// Removes the last element of the backing at `values` of `length` values and answers it, or
/// `undefined` for an empty one. `None` (leaving at `miss`) at a hole, which the prototypes
/// answer. The element's count among the backing's others follows (`elements::recount`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn pop_last<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let empty = stage.eq_imm(length, 0u32);
    stage.choose_leaving(
        empty,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| Some(stage.constant(Value::UNDEFINED.to_bits())),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| pop_present(stage, values, length, miss),
    )
}

/// The pop of a non-empty dense backing: its last element is read (a hole misses), and the
/// backing's others count and its length drop past it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn pop_present<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let one = stage.constant(1);
    let last = stage.sub(length, one);
    let offset = stage.mul_imm(last, size_of::<Value>() as u64);
    let address = stage.add(values, offset);
    let value = stage.load_u64(Region::Elements.mutable(), address, 0);
    let present = stage.ne_imm(value, Value::DELETED.to_bits());
    stage.guard(present, miss)?;
    let others = stage.load_u32(
        Region::Elements.mutable(),
        values,
        from_values(ELEMENT_RUN_OTHERS_OFFSET),
    );
    let (added, removed) = (stage.constant(0), other(stage, value));
    let others = recount(stage, others, added, removed);
    stage.store_u32(
        Region::Elements.mutable(),
        values,
        from_values(ELEMENT_RUN_OTHERS_OFFSET),
        others,
    );
    stage.store_u32(
        Region::Elements.mutable(),
        values,
        from_values(ELEMENT_RUN_LEN_OFFSET),
        last,
    );
    Some(value)
}

/// `pop()` of the dense array `backing` (`pop_last`), where its backing is resizable
/// (`elements::writable_backing`): the generic steps' Set of `length` is then one store. The
/// caller retires the array storage proofs a shrinking backing falsifies.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn array_pop<S: ArenaStage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    let backing = resizable_backing(stage, backing, miss)?;
    pop_last(stage, backing.values, backing.length, miss)
}

/// A native of a dense array's backing: `push(value)` within `room` values (`array_push_one`;
/// the caller proves the store unlogged, `unreferenced`), or `pop()` (`array_pop`). The
/// interpreter (`concrete_array_push`, `concrete_array_pop`), the b-jit's builtin rows and the
/// u-jit's lowering run it through the one step, `step_array_native_of`.
#[derive(Clone, Copy)]
pub enum ArrayNative<W> {
    /// `push(value)` where the backing has room for `room` values.
    Push { room: W, value: W },
    /// `pop()`.
    Pop,
}

/// The value word `native` answers on the dense array `backing`: the one step of an array
/// native, on any stage. `None` (leaving at `miss`, before any write) where its row leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_array_native_of<S: ArenaStage>(
    stage: &mut S,
    native: ArrayNative<S::Word>,
    backing: Backing<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    match native {
        ArrayNative::Push { room, value } => array_push_one(stage, backing, room, value, miss),
        ArrayNative::Pop => array_pop(stage, backing, miss),
    }
}

/// Whether the Number word `number` of `domain` is a finite integral value
/// (`Number.isInteger` of a Number): an int32 always, a double when truncation leaves it and
/// it differs from itself by something other than NaN, which only infinities do.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn is_integral<S: NumericStage>(stage: &mut S, domain: Domain, number: S::Word) -> S::Cond {
    match domain {
        Domain::Int32 => stage.relation(NumberRelation::Equal, domain, number, number),
        Domain::Float64 => {
            let truncated = stage.float_unary(FloatUnary::Trunc, number);
            let whole = stage.relation(NumberRelation::Equal, domain, number, truncated);
            let spread = stage.float_arithmetic(NumberArithmetic::Subtract, number, number);
            let finite = stage.relation(NumberRelation::Equal, domain, spread, spread);
            stage.both(whole, finite)
        }
    }
}

/// The interpreter's `Number.isInteger`, `isSafeInteger`, `isNaN` or `isFinite` of `value`
/// (`call_native::step_number_native_of`): false for any value that is no Number.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn concrete_number_predicate(
    native: super::call_native::NumberNative,
    value: Value,
) -> bool {
    let mut stage = Concrete::new();
    let answer =
        super::call_native::step_number_native_of(&mut stage, native, &[value.to_bits()], ());
    answer == Some(Value::boolean(true).to_bits())
}

/// SameValue of the Numbers `left` and `right` (`call_native::NumberNative::SameValue`); `None`
/// when either is no Number.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn concrete_same_number(left: Value, right: Value) -> Option<bool> {
    let mut stage = Concrete::new();
    let answer = super::call_native::step_number_native_of(
        &mut stage,
        super::call_native::NumberNative::SameValue,
        &[left.to_bits(), right.to_bits()],
        (),
    )?;
    Some(answer == Value::boolean(true).to_bits())
}

/// The interpreter's `push` of `array` (`step_array_native_of`), a direct array among the records at
/// of `heap` whose backing has room for `room` values: the new length.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn concrete_array_push(
    heap: &crate::heap::Heap,
    array: Value,
    room: usize,
    value: Value,
) -> Option<Value> {
    let mut stage = Concrete::reading(heap);
    let backing = array_backing(&mut stage, array.to_bits(), ())?;
    step_array_native_of(
        &mut stage,
        ArrayNative::Push {
            room: room as u64,
            value: value.to_bits(),
        },
        backing,
        (),
    )
    .map(Value::from_bits)
}

/// The interpreter's `pop` of `array` (`step_array_native_of`), a direct array among the records of `heap`.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn concrete_array_pop(heap: &crate::heap::Heap, array: Value) -> Option<Value> {
    let mut stage = Concrete::reading(heap);
    let backing = array_backing(&mut stage, array.to_bits(), ())?;
    step_array_native_of(&mut stage, ArrayNative::Pop, backing, ()).map(Value::from_bits)
}

#[cfg(test)]
mod tests;
