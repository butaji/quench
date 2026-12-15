//! Fusion of a literal store with the affine progression around it. Install
//! proves the dataflow. Execution only proves the changing operand values
//! and backing. The scalar update after the last store is never consumed.
use super::{Arenas, Comparison, Concrete, NumberOperation, NumericFrame, Operation, elements};
use super::meaning_facts::jump_destination;
use super::register_frame::Row;
use crate::Value;
use crate::bytecode::{Operand, Register, WideInstruction};
use crate::vm::operations::{NumberArithmetic, NumberRelation};
use core::num::NonZeroU32;

type Op = Operation<u64, ()>;

/// The upper five bytes of a fused record are free above the raw links
/// and feedback. A function with larger register numbers keeps scalar rows.
pub struct AffineStore {
    counter: Register,
    bound: Register,
    stride: Register,
    offset: Operand,
    subtract: bool,
    strict_bound: bool,
}

impl AffineStore {
    // Comparison and address precede the literal pair. Increment and
    // latch follow it. No other effects may occur between traversals.
    const BEFORE: usize = 2;
    const LINKS: usize = Self::BEFORE + 2 + 2;
    const PRESENT: u8 = 1 << 2;
    const SUBTRACT: u8 = 1 << 3;
    const STRICT: u8 = 1 << 4;

    /// The pair installer already established that the literal reaches
    /// this store. The jump must return exactly to the guarding comparison.
    pub fn install(code: &[WideInstruction], literal: usize) -> Option<u64> {
        let start = literal.checked_sub(Self::BEFORE)?;
        let [test, index, _, store, update, jump] = *code.get(start..)?.first_chunk::<{ Self::LINKS }>()?;
        if jump_destination(jump)? != start {
            return None;
        }
        let Op::ElementWrite { key, base, value, .. } = Op::decode_element(store)? else {
            return None;
        };
        let (counter, bound, strict_bound) = guard(test)?;
        let (offset, subtract) = address(index, counter, key)?;
        let stride = increment(update, counter)?;
        let written = [counter, key, value];
        if counter == key || counter == value || key == value
            || written.contains(&base) || written.contains(&bound) || written.contains(&stride)
        {
            return None;
        }
        Self { counter, bound, stride, offset, subtract, strict_bound }.encode()
    }

    fn encode(self) -> Option<u64> {
        let [lo, hi] = self.offset.0.to_le_bytes();
        let mut flags = Self::PRESENT;
        if self.subtract { flags |= Self::SUBTRACT; }
        if self.strict_bound { flags |= Self::STRICT; }
        Some(u64::from_le_bytes([
            flags, 0, 0, self.counter.raw().try_into().ok()?, self.bound.raw().try_into().ok()?,
            self.stride.raw().try_into().ok()?, lo, hi,
        ]))
    }

    /// # Safety
    /// The mode must belong to the installed literal pair in the active frame.
    #[inline(always)]
    pub unsafe fn installed(mode: u64) -> Option<Self> {
        let [flags, _, _, counter, bound, stride, lo, hi] = mode.to_le_bytes();
        (flags & Self::PRESENT != 0).then_some(Self {
            counter: Register::from_raw(u16::from(counter)),
            bound: Register::from_raw(u16::from(bound)),
            stride: Register::from_raw(u16::from(stride)),
            offset: Operand(u16::from_le_bytes([lo, hi])),
            subtract: flags & Self::SUBTRACT != 0,
            strict_bound: flags & Self::STRICT != 0,
        })
    }

    /// A prefix of additional taken edges. Both the counter and the
    /// derived index must remain representable at every intermediate step.
    fn progression(
        &self,
        mut read: impl FnMut(Register) -> Option<i32>,
        constant: impl FnOnce(Operand) -> Option<i32>,
        fuel: u32,
    ) -> Option<(i32, elements::FillRange)> {
        let current = read(self.counter)?;
        let end = read(self.bound)?.checked_sub(i32::from(self.strict_bound))?;
        let stride = NonZeroU32::new(u32::try_from(read(self.stride)?).ok()?)?;
        let next = current.checked_add(stride.get() as i32)?;
        if next > end { return None; }
        let offset = constant(self.offset)?;
        let first = if self.subtract { next.checked_sub(offset)? } else { next.checked_add(offset)? };
        let first = u32::try_from(first).ok()?;
        let distance = end.abs_diff(next).min(i32::MAX as u32 - first);
        let count = (distance / stride.get() + 1).min(fuel);
        Some((next, elements::FillRange::new(first, count, stride)?))
    }

    /// Only entered after a successful scalar write has published feedback.
    /// Leave the last increment, its backedge and the exit test to their rows.
    #[inline]
    pub fn repeat<F: NumericFrame<Concrete<Arenas>>>(
        self,
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        store: Op,
        constant: impl FnOnce(Operand) -> Option<i32>,
        fuel: u32,
    ) -> Option<u32> {
        let Op::ElementWrite { key, base, value, .. } = store else { return None };
        frame.tagged_number_fact()?;
        let element = elements::immediate(Value::from_bits(frame.tagged(stage, value)))?;
        let (next, range) = self.progression(|r| Value::from_bits(frame.tagged(stage, r)).as_int(), constant, fuel)?;
        let done = range.store(stage, frame, base, element)?;
        let last = next.wrapping_add_unsigned(done.delta());
        let counter = frame.int_result(stage, u64::from(last as u32));
        let index = frame.int_result(stage, u64::from(done.last()));
        Row::write(self.counter, counter, frame.int_fact())
            .seq(Row::write(key, index, frame.int_fact()))
            .commit(stage, frame);
        Some(done.count())
    }
}

fn guard(test: WideInstruction) -> Option<(Register, Register, bool)> {
    let Op::CompareJump {
        comparison: Comparison::Relation { relation, .. }, left, right, negate: true,
    } = Op::decode_generic(test)? else { return None };
    let strict = match relation {
        NumberRelation::LessThan => true,
        NumberRelation::LessEqual => false,
        _ => return None,
    };
    Some((left.register_index()?, right.register_index()?, strict))
}

fn address(index: WideInstruction, counter: Register, key: Register) -> Option<(Operand, bool)> {
    let Op::Number(NumberOperation::Arithmetic(row)) = Op::decode_generic(index)? else {
        return None;
    };
    if row.left.register_index()? != counter || row.destination != key {
        return None;
    }
    row.right.constant_index()?;
    match row.operation {
        NumberArithmetic::Add => Some((row.right, false)),
        NumberArithmetic::Subtract => Some((row.right, true)),
        _ => None,
    }
}

fn increment(update: WideInstruction, counter: Register) -> Option<Register> {
    let Op::Number(NumberOperation::Arithmetic(row)) = Op::decode_generic(update)? else {
        return None;
    };
    if row.left.register_index()? != counter || row.destination != counter
        || row.operation != NumberArithmetic::Add
    {
        return None;
    }
    row.right.register_index()
}
