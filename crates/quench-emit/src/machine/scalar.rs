//! The scalar family of the machine: `MachineScalar` as Cranelift arithmetic by op row. Every rule
//! written over the operators (traps, their order, NaN canonicalization) is the interpreter's
//! (`staged::wasm`, `staged::wasm_float`); this file only says what one operator is on the machine.

use crate::builder::Builder;
use super::{machine_type, of_in_lane};
use cranelift_codegen::ir::{
    self, InstBuilder, MemFlagsData,
    condcodes::{FloatCC, IntCC},
    immediates::{Ieee32, Ieee64},
    types,
};
use cranelift_frontend::FunctionBuilder;
use quench_runtime::staged::machine::{Binary, Lane, MachineScalar, Order, Relation, Staged, Unary};
/// The width of a 64-bit integer, which a constant's bits are compared and shifted against.
const WIDE_INTEGER_BITS: u32 = 64;

/// The integer condition of `relation`, built from the order it tests and its signedness
/// (`Relation::order`); `None` for a float relation.
fn integer_condition(relation: Relation) -> Option<IntCC> {
    let (order, false) = relation.order() else {
        return None;
    };
    let signed = relation.is_signed();
    Some(match order {
        Order::Equal => IntCC::Equal,
        Order::NotEqual => IntCC::NotEqual,
        Order::Unordered | Order::UnorderedEqual => return None,
        _ => ordering_condition(order, signed),
    })
}

/// The integer condition of an ordering `order` (`Less` through `GreaterEqual`), by signedness.
fn ordering_condition(order: Order, signed: bool) -> IntCC {
    let (less, less_equal, greater, greater_equal) = if signed {
        (
            IntCC::SignedLessThan,
            IntCC::SignedLessThanOrEqual,
            IntCC::SignedGreaterThan,
            IntCC::SignedGreaterThanOrEqual,
        )
    } else {
        (
            IntCC::UnsignedLessThan,
            IntCC::UnsignedLessThanOrEqual,
            IntCC::UnsignedGreaterThan,
            IntCC::UnsignedGreaterThanOrEqual,
        )
    };
    match order {
        Order::Less => less,
        Order::LessEqual => less_equal,
        Order::Greater => greater,
        Order::GreaterEqual => greater_equal,
        _ => unreachable!("an ordering relation"),
    }
}

/// The float condition of `relation` (`Relation::order`); `None` for an integer relation.
fn float_condition(relation: Relation) -> Option<FloatCC> {
    let (order, true) = relation.order() else {
        return None;
    };
    Some(match order {
        Order::Equal => FloatCC::Equal,
        Order::NotEqual => FloatCC::NotEqual,
        Order::Less => FloatCC::LessThan,
        Order::LessEqual => FloatCC::LessThanOrEqual,
        Order::Greater => FloatCC::GreaterThan,
        Order::GreaterEqual => FloatCC::GreaterThanOrEqual,
        Order::Unordered => FloatCC::Unordered,
        Order::UnorderedEqual => FloatCC::UnorderedOrEqual,
    })
}

fn constant(builder: &mut FunctionBuilder<'_>, lane: Lane, bits: i64) -> ir::Value {
    let ins = builder.ins();
    match lane {
        Lane::F32 => ins.f32const(Ieee32::with_bits(bits as u32)),
        Lane::F64 => ins.f64const(Ieee64::with_bits(bits as u64)),
        _ => ins.iconst(machine_type(lane), bits),
    }
}

/// `a * bits` as a shift when `bits` is a positive power of two, which the backend folds into the
/// addressing of the access it feeds; otherwise an integer multiply by the immediate.
fn mul_by_immediate(builder: &mut FunctionBuilder<'_>, a: ir::Value, bits: i64) -> ir::Value {
    let ins = builder.ins();
    if bits > 0 && (bits as u64).is_power_of_two() {
        ins.ishl_imm_s(a, bits.trailing_zeros() as i64)
    } else {
        ins.imul_imm_s(a, bits)
    }
}

/// One two-operand row as its Cranelift instruction: every operator is one arm, so no row falls through.
fn binary(
    builder: &mut FunctionBuilder<'_>,
    operation: Binary,
    a: ir::Value,
    b: ir::Value,
) -> ir::Value {
    match operation {
        Binary::FloatAdd
        | Binary::FloatSub
        | Binary::FloatMul
        | Binary::FloatDiv
        | Binary::FloatMax
        | Binary::FloatMin
        | Binary::FloatCopySign => float_binary(builder, operation, a, b),
        Binary::And
        | Binary::Or
        | Binary::Xor
        | Binary::ShiftLeft
        | Binary::ShiftRightUnsigned
        | Binary::ShiftRightSigned
        | Binary::RotateLeft
        | Binary::RotateRight => bitwise_binary(builder, operation, a, b),
        _ => integer_binary(builder, operation, a, b),
    }
}

/// The integer arithmetic rows: wrapping add, sub and multiply, the high halves, and division.
fn integer_binary(
    builder: &mut FunctionBuilder<'_>,
    operation: Binary,
    a: ir::Value,
    b: ir::Value,
) -> ir::Value {
    let ins = builder.ins();
    match operation {
        Binary::Add => ins.iadd(a, b),
        Binary::Sub => ins.isub(a, b),
        Binary::Mul => ins.imul(a, b),
        Binary::MulHighSigned => ins.smulhi(a, b),
        Binary::MulHighUnsigned => ins.umulhi(a, b),
        Binary::DivideSigned => ins.sdiv(a, b),
        Binary::DivideUnsigned => ins.udiv(a, b),
        Binary::RemainderSigned => ins.srem(a, b),
        Binary::RemainderUnsigned => ins.urem(a, b),
        _ => unreachable!("a row of another family"),
    }
}

/// The bit rows: logical operators, shifts and rotations.
fn bitwise_binary(
    builder: &mut FunctionBuilder<'_>,
    operation: Binary,
    a: ir::Value,
    b: ir::Value,
) -> ir::Value {
    let ins = builder.ins();
    match operation {
        Binary::And => ins.band(a, b),
        Binary::Or => ins.bor(a, b),
        Binary::Xor => ins.bxor(a, b),
        Binary::ShiftLeft => ins.ishl(a, b),
        Binary::ShiftRightUnsigned => ins.ushr(a, b),
        Binary::ShiftRightSigned => ins.sshr(a, b),
        Binary::RotateLeft => ins.rotl(a, b),
        Binary::RotateRight => ins.rotr(a, b),
        _ => unreachable!("a row of another family"),
    }
}

/// The float rows.
fn float_binary(
    builder: &mut FunctionBuilder<'_>,
    operation: Binary,
    a: ir::Value,
    b: ir::Value,
) -> ir::Value {
    let ins = builder.ins();
    match operation {
        Binary::FloatAdd => ins.fadd(a, b),
        Binary::FloatSub => ins.fsub(a, b),
        Binary::FloatMul => ins.fmul(a, b),
        Binary::FloatDiv => ins.fdiv(a, b),
        Binary::FloatMax => ins.fmax(a, b),
        Binary::FloatMin => ins.fmin(a, b),
        Binary::FloatCopySign => ins.fcopysign(a, b),
        _ => unreachable!("a row of another family"),
    }
}

/// The wrapped result of a signed integer row and whether it overflowed.
fn overflowing(
    builder: &mut FunctionBuilder<'_>,
    operation: Binary,
    a: ir::Value,
    b: ir::Value,
) -> (ir::Value, ir::Value) {
    let ins = builder.ins();
    match operation {
        Binary::Add => ins.sadd_overflow(a, b),
        Binary::Sub => ins.ssub_overflow(a, b),
        Binary::Mul => ins.smul_overflow(a, b),
        _ => unreachable!("a row with no overflow flag"),
    }
}

/// The bits `raw` holds at `width` (a constant's, as an integer of that width): (zero-extended, sign-extended).
fn fit(raw: u64, width: u32) -> (u64, i64) {
    let unsigned = if width >= WIDE_INTEGER_BITS {
        raw
    } else {
        raw & ((1u64 << width) - 1)
    };
    let signed = if width >= WIDE_INTEGER_BITS {
        raw as i64
    } else {
        ((unsigned << (WIDE_INTEGER_BITS - width)) as i64) >> (WIDE_INTEGER_BITS - width)
    };
    (unsigned, signed)
}

/// The integer constant `value` is, at its type's width: (zero-extended, sign-extended) bits.
pub fn known_integer(builder: &FunctionBuilder<'_>, value: ir::Value) -> Option<(u64, i64)> {
    let dfg = &builder.func.dfg;
    let ir::InstructionData::UnaryImm {
        opcode: ir::Opcode::Iconst,
        imm,
    } = dfg.insts[dfg.value_def(value).inst()?]
    else {
        return None;
    };
    Some(fit(imm.bits() as u64, dfg.value_type(value).bits()))
}

/// An integer relation between two known constants, decided while lowering: specialization
/// leaves no comparison it can answer (a cell index against a known count, a known tag).
fn decided(
    relation: Relation,
    (a_unsigned, a_signed): (u64, i64),
    (b_unsigned, b_signed): (u64, i64),
) -> Option<bool> {
    let (order, false) = relation.order() else {
        return None;
    };
    let ordering = if relation.is_signed() {
        a_signed.cmp(&b_signed)
    } else {
        a_unsigned.cmp(&b_unsigned)
    };
    Some(match order {
        Order::Equal => ordering.is_eq(),
        Order::NotEqual => ordering.is_ne(),
        Order::Less => ordering.is_lt(),
        Order::LessEqual => ordering.is_le(),
        Order::Greater => ordering.is_gt(),
        Order::GreaterEqual => ordering.is_ge(),
        Order::Unordered | Order::UnorderedEqual => return None,
    })
}

fn compare(
    builder: &mut FunctionBuilder<'_>,
    relation: Relation,
    a: ir::Value,
    b: ir::Value,
) -> ir::Value {
    if let (Some(a), Some(b)) = (known_integer(builder, a), known_integer(builder, b))
        && let Some(holds) = decided(relation, a, b)
    {
        return builder.ins().iconst(types::I8, i64::from(holds));
    }
    let ins = builder.ins();
    match float_condition(relation) {
        Some(condition) => ins.fcmp(condition, a, b),
        None => ins.icmp(integer_condition(relation).expect("a relation"), a, b),
    }
}

fn compare_imm(
    builder: &mut FunctionBuilder<'_>,
    relation: Relation,
    a: ir::Value,
    bits: i64,
) -> ir::Value {
    if let Some(known) = known_integer(builder, a) {
        let width = builder.func.dfg.value_type(a).bits();
        if let Some(holds) = decided(relation, known, fit(bits as u64, width)) {
            return builder.ins().iconst(types::I8, i64::from(holds));
        }
    }
    let condition = integer_condition(relation).expect("an integer relation");
    let ins = builder.ins();
    if relation.is_signed() {
        ins.icmp_imm_s(condition, a, bits)
    } else {
        ins.icmp_imm_u(condition, a, bits)
    }
}

fn unary(builder: &mut FunctionBuilder<'_>, operation: Unary, a: ir::Value) -> ir::Value {
    // A value already of the lane's width is its own narrowing: its representation proved it.
    if let Unary::Narrow(lane) = operation
        && builder.func.dfg.value_type(a) == machine_type(lane)
    {
        return a;
    }
    match operation {
        Unary::ZeroExtend(_)
        | Unary::SignExtend(_)
        | Unary::Narrow(_)
        | Unary::Bitcast(_) => width_unary(builder, operation, a),
        Unary::Promote
        | Unary::Demote
        | Unary::FromSigned(_)
        | Unary::FromUnsigned(_)
        | Unary::ToSignedSaturating(_)
        | Unary::ToUnsignedSaturating(_) => conversion_unary(builder, operation, a),
        Unary::LeadingZeros | Unary::TrailingZeros | Unary::PopulationCount => {
            bit_unary(builder, operation, a)
        }
        _ => float_unary(builder, operation, a),
    }
}

/// The integer width changes and the bit reinterpretation, each to the lane's machine type.
fn width_unary(builder: &mut FunctionBuilder<'_>, operation: Unary, a: ir::Value) -> ir::Value {
    let ins = builder.ins();
    match operation {
        Unary::ZeroExtend(lane) => ins.uextend(machine_type(lane), a),
        Unary::SignExtend(lane) => ins.sextend(machine_type(lane), a),
        Unary::Narrow(lane) => ins.ireduce(machine_type(lane), a),
        Unary::Bitcast(lane) => ins.bitcast(machine_type(lane), MemFlagsData::new(), a),
        _ => unreachable!("a row of another family"),
    }
}

/// The float width changes and the conversions between integers and floats.
fn conversion_unary(builder: &mut FunctionBuilder<'_>, operation: Unary, a: ir::Value) -> ir::Value {
    let ins = builder.ins();
    match operation {
        Unary::Promote => ins.fpromote(types::F64, a),
        Unary::Demote => ins.fdemote(types::F32, a),
        Unary::FromSigned(lane) => ins.fcvt_from_sint(machine_type(lane), a),
        Unary::FromUnsigned(lane) => ins.fcvt_from_uint(machine_type(lane), a),
        Unary::ToSignedSaturating(lane) => ins.fcvt_to_sint_sat(machine_type(lane), a),
        Unary::ToUnsignedSaturating(lane) => ins.fcvt_to_uint_sat(machine_type(lane), a),
        _ => unreachable!("a row of another family"),
    }
}

/// The bit counts of an integer.
fn bit_unary(builder: &mut FunctionBuilder<'_>, operation: Unary, a: ir::Value) -> ir::Value {
    let ins = builder.ins();
    match operation {
        Unary::LeadingZeros => ins.clz(a),
        Unary::TrailingZeros => ins.ctz(a),
        Unary::PopulationCount => ins.popcnt(a),
        _ => unreachable!("a row of another family"),
    }
}

/// The float negation, absolute value, rounding and square root.
fn float_unary(builder: &mut FunctionBuilder<'_>, operation: Unary, a: ir::Value) -> ir::Value {
    let ins = builder.ins();
    match operation {
        Unary::FloatNegate => ins.fneg(a),
        Unary::FloatAbsolute => ins.fabs(a),
        Unary::Ceiling => ins.ceil(a),
        Unary::Floor => ins.floor(a),
        Unary::Truncate => ins.trunc(a),
        Unary::Nearest => ins.nearest(a),
        Unary::SquareRoot => ins.sqrt(a),
        _ => unreachable!("a row of another family"),
    }
}

impl<'b> MachineScalar for Builder<'b> {
    fn raw_lane(&mut self, _staged: Staged, value: ir::Value) -> Lane {
        of_in_lane(self.function_builder().func.dfg.value_type(value))
    }
    fn raw_const(&mut self, _staged: Staged, lane: Lane, bits: i64) -> ir::Value { constant(self.function_builder(), lane, bits) }
    fn raw_binary(&mut self, _staged: Staged, operation: Binary, a: ir::Value, b: ir::Value) -> ir::Value {
        binary(self.function_builder(), operation, a, b)
    }
    fn raw_binary_overflow(&mut self, _staged: Staged, operation: Binary, a: ir::Value, b: ir::Value) -> (ir::Value, ir::Value) {
        overflowing(self.function_builder(), operation, a, b)
    }
    fn raw_compare(&mut self, _staged: Staged, relation: Relation, a: ir::Value, b: ir::Value) -> ir::Value {
        compare(self.function_builder(), relation, a, b)
    }
    fn raw_compare_imm(&mut self, _staged: Staged, relation: Relation, a: ir::Value, bits: i64) -> ir::Value {
        compare_imm(self.function_builder(), relation, a, bits)
    }
    /// The immediate forms, as `Stage::add_imm` and its siblings: a constant an operand of the
    /// instruction, where the trait's default materializes a register holding it. A power-of-two
    /// product is a shift, which the backend folds into the addressing of the access it feeds.
    fn raw_binary_imm(&mut self, staged: Staged, operation: Binary, a: ir::Value, bits: i64) -> ir::Value {
        let ins = self.function_builder().ins();
        match operation {
            Binary::Add => ins.iadd_imm_s(a, bits),
            // No `isub_imm`: a subtraction is the addition of the negated immediate.
            Binary::Sub => ins.iadd_imm_s(a, bits.wrapping_neg()),
            Binary::Mul => mul_by_immediate(self.function_builder(), a, bits),
            Binary::ShiftLeft => ins.ishl_imm_s(a, bits),
            Binary::ShiftRightUnsigned => ins.ushr_imm_s(a, bits),
            Binary::ShiftRightSigned => ins.sshr_imm_s(a, bits),
            Binary::And => ins.band_imm_s(a, bits),
            Binary::Or => ins.bor_imm_s(a, bits),
            Binary::Xor => ins.bxor_imm_s(a, bits),
            _ => {
                let lane = self.raw_lane(staged, a);
                let b = self.raw_const(staged, lane, bits);
                self.raw_binary(staged, operation, a, b)
            }
        }
    }
    fn raw_select(&mut self, _staged: Staged, cond: ir::Value, then: ir::Value, otherwise: ir::Value) -> ir::Value {
        self.function_builder().ins().select(cond, then, otherwise)
    }
    fn raw_unary(&mut self, _staged: Staged, operation: Unary, a: ir::Value) -> ir::Value {
        unary(self.function_builder(), operation, a)
    }
}
