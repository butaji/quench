//! A unit-stride prefix shared by counted windows and relational loops.
use super::wasm_jump::{WasmJump, WasmRelation, WasmRight};
use super::{
    Arenas, Comparison, Concrete, NumberOperation, NumericFrame, Operation, register_frame::Row,
};
use crate::Value;
use crate::bytecode::{Op, Operand, Register, WideInstruction};
use crate::vm::operations::NumberRelation;
use std::num::NonZeroU32;

/// Maximum number of backward jumps between interrupt checks in either
/// the packed interpreter or an installed lane.
pub const BACK_EDGE_BATCH: u32 = 4096;

/// A decoded forward step on the same counter, shared by reductions and copies.
pub(super) fn unit_increment(step: WideInstruction, counter: Register) -> Option<()> {
    let Operation::Number(NumberOperation::IncDec(inc)) =
        Operation::<u64, ()>::decode_value(step)?
    else {
        return None;
    };
    (!inc.decrement && inc.source == counter && inc.destination == counter).then_some(())
}

pub(super) struct UnitPrefix {
    first: u32,
    count: NonZeroU32,
}

impl UnitPrefix {
    pub(super) fn new(first: i32, remaining: u32, fuel: u32) -> Option<Self> {
        let first = u32::try_from(first).ok()?;
        let count = remaining.min(fuel).min(i32::MAX as u32 - first);
        Some(Self {
            first,
            count: NonZeroU32::new(count)?,
        })
    }

    pub(super) fn first(&self) -> u32 {
        self.first
    }

    pub(super) fn count(&self) -> u32 {
        self.count.get()
    }

    /// A constant increment is monotone. The two endpoints bound every
    /// intermediate sum, and the product of the i32 operands fits i64.
    #[inline(never)]
    pub(super) fn sum(&self, start: i32, delta: i32) -> Option<i32> {
        i32::try_from(i64::from(start) + i64::from(delta) * i64::from(self.count())).ok()
    }
}

pub(super) fn bounds(test: WideInstruction) -> Option<(Register, Register, bool)> {
    let (counter, limit, strict) = bound_operand(test)?;
    Some((counter, limit.register_index()?, strict))
}

pub(super) fn bound_operand(test: WideInstruction) -> Option<(Register, Operand, bool)> {
    let Operation::CompareJump {
        comparison: Comparison::Relation { relation, .. },
        left,
        right,
        negate: true,
    } = Operation::<u64, ()>::decode_generic(test)?
    else {
        return None;
    };
    let strict = match relation {
        NumberRelation::LessThan => true,
        NumberRelation::LessEqual => false,
        _ => return None,
    };
    Some((left.register_index()?, right, strict))
}

// Fused records reserve the upper five bytes for three registers and a
// constant operand. The raw links and feedback keep their original bits.
const PRESENT: u8 = 1 << 2;
const SUBTRACT: u8 = 1 << 3;
const STRICT: u8 = 1 << 4;

pub(super) fn encode(
    registers: [Register; 3],
    operand: Operand,
    strict: bool,
    subtract: bool,
) -> Option<u64> {
    Some(encode_registers(registers, strict, subtract)? | (u64::from(operand.0) << 48))
}

fn encode_registers(registers: [Register; 3], strict: bool, subtract: bool) -> Option<u64> {
    let [a, b, c] = registers.map(|r| u8::try_from(r.raw()).ok());
    let flags = PRESENT | if strict { STRICT } else { 0 } | if subtract { SUBTRACT } else { 0 };
    Some(u64::from_le_bytes([flags, 0, 0, a?, b?, c?, 0, 0]))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn decode(mode: u64) -> Option<([Register; 3], Operand, bool, bool)> {
    let [flags, _, _, a, b, c, lo, hi] = mode.to_le_bytes();
    let registers = [a, b, c].map(|r| Register::from_raw(u16::from(r)));
    (flags & PRESENT != 0).then_some((
        registers,
        Operand(u16::from_le_bytes([lo, hi])),
        flags & STRICT != 0,
        flags & SUBTRACT != 0,
    ))
}

fn independent(counter: Register, bound: Register, sum: Register) -> Option<[Register; 3]> {
    (counter != bound && sum != counter && sum != bound).then_some([counter, bound, sum])
}

/// A relational induction edge with one independent affine update.
#[derive(Clone, Copy)]
pub struct RelationalAdd {
    counter: Register,
    bound: Register,
    sum: Register,
    delta: Operand,
    strict: bool,
}

impl RelationalAdd {
    /// The update and increment must return to the comparison through one
    /// unconditional jump. Both row pairs share the same register proof.
    pub fn install(code: &[WideInstruction], latch: usize) -> Option<u64> {
        let head = latch.checked_sub(2)?;
        let [test, update, step, jump] = *code.get(head..)?.first_chunk::<4>()?;
        if jump.op() != Op::Jump || jump.jump_target() as usize != head {
            return None;
        }
        if step.op() == Op::WasmI32AddImmediate {
            return Self::immediate_pair(test, update, step);
        }
        let plan = Self::script(test, update, step)?;
        encode([plan.counter, plan.bound, plan.sum], plan.delta, plan.strict, false)
    }

    /// Prove the three rows preceding a jump back to the comparison.
    /// Packed execution consumes the proof directly. Lane installation
    /// encodes the same proof in the record's mode word.
    pub(crate) fn script(
        test: WideInstruction,
        update: WideInstruction,
        step: WideInstruction,
    ) -> Option<Self> {
        let (counter, bound, strict) = bounds(test)?;
        let (sum, delta) = Operation::<u64, ()>::decode_generic(update)?.additive_recurrence()?;
        unit_increment(step, counter)?;
        independent(counter, bound, sum)?;
        Some(Self { counter, bound, sum, delta, strict })
    }

    /// Two in-place i32 additions. The update record owns its full signed
    /// immediate. Only the register proof and bound need space in the plan.
    fn immediate_pair(
        test: WideInstruction,
        update: WideInstruction,
        step: WideInstruction,
    ) -> Option<u64> {
        let WasmJump::Compare {
            relation,
            left: counter,
            right: WasmRight::Register(bound),
        } = WasmJump::decode(test)?
        else {
            return None;
        };
        let strict = match relation {
            WasmRelation::Greater { signed: true } => false,
            WasmRelation::GreaterEqual { signed: true } => true,
            _ => return None,
        };
        if update.op() != Op::WasmI32AddImmediate
            || step.imm() != 1
            || step.register_b() != counter
            || step.result_register() != counter
            || update.result_register() != update.register_b()
        {
            return None;
        }
        encode_registers(
            independent(counter, bound, update.register_b())?,
            strict,
            false,
        )
    }

    /// # Safety
    /// The mode belongs to the installed recurrence in this frame. The
    /// immediate pair supplies its own delta from the first instruction.
    pub unsafe fn installed(mode: u64) -> Option<Self> {
        let ([counter, bound, sum], delta, strict, _) = decode(mode)?;
        Some(Self {
            counter,
            bound,
            sum,
            delta,
            strict,
        })
    }

    /// Resume at the comparison. Only full traversals can be consumed.
    pub fn repeat<F: NumericFrame<Concrete<Arenas>>>(
        self,
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        constant: impl FnOnce(Operand) -> Option<i32>,
        fuel: u32,
    ) -> Option<u32> {
        frame.tagged_number_fact()?;
        let mut read = |r| Value::from_bits(frame.tagged(stage, r)).as_int();
        let first = read(self.counter)?;
        let bound = read(self.bound)?;
        let start = read(self.sum)?;
        let remaining = i64::from(bound) - i64::from(first) + i64::from(!self.strict);
        let prefix = UnitPrefix::new(first, remaining.try_into().ok()?, fuel)?;
        let result = prefix.sum(start, constant(self.delta)?)?;
        let next = frame.int_result(stage, u64::from(prefix.first() + prefix.count()));
        let sum = frame.int_result(stage, u64::from(result as u32));
        Row::write(self.sum, sum, frame.int_fact())
            .seq(Row::write(self.counter, next, frame.int_fact()))
            .commit(stage, frame);
        Some(prefix.count())
    }
}

/// Address of the last write relative to the inclusive loop limit.
/// A nonempty unit-stride run starting at key K when the first limit
/// admitting a visit is L ends at key K + (limit - L).
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct UnitWrites(());

impl UnitWrites {
    pub(crate) fn prove(stride: i32) -> Option<Self> {
        (stride == 1).then_some(Self(()))
    }

    pub(crate) fn last_offset(self, first_key: i64, first_limit: i64) -> Option<i64> {
        first_key.checked_sub(first_limit)
    }
}

/// A repeated store can vary between visits while remaining a pure
/// function of its key. Resolve the key only at an observed element.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum IndexedValue<T, A = std::convert::Infallible> {
    Constant(T),
    Key,
    Argument(A),
}

impl<T, A> IndexedValue<T, A> {
    /// The caller supplies a unit counter. Matching seeds establish
    /// equality at every visit, including after a repeated call.
    pub(crate) fn bind(self, proof: impl FnOnce(A) -> Option<(UnitWrites, i32, i32)>) -> Option<IndexedValue<T>> {
        match self {
            Self::Constant(value) => Some(IndexedValue::Constant(value)),
            Self::Key => Some(IndexedValue::Key),
            Self::Argument(arg) => {
                let (run, seed, counter) = proof(arg)?;
                (run.last_offset(i64::from(seed), i64::from(counter))? == 0).then_some(IndexedValue::Key)
            }
        }
    }

    pub(crate) fn map<U>(self, f: impl FnOnce(T) -> U) -> IndexedValue<U, A> {
        match self {
            Self::Constant(value) => IndexedValue::Constant(f(value)),
            Self::Key => IndexedValue::Key,
            Self::Argument(arg) => IndexedValue::Argument(arg),
        }
    }

}

impl<T> IndexedValue<T> {
    pub(crate) fn at(self, key: impl FnOnce() -> T) -> T {
        match self {
            Self::Constant(value) => value,
            Self::Key => key(),
        }
    }
}
