//! The scalar family of the machine: `MachineScalar` as Cranelift arithmetic by op row, and the
//! Wasm operator layer (`MachineStage`) of the Wasm tier composed from those rows. Every rule
//! written over the operators (traps, their order, NaN canonicalization) is the interpreter's
//! (`staged::wasm`, `staged::wasm_float`); this file only says what one operator is on the machine.

use quench_runtime::staged::machine::Staged;
use super::super::{Emitter, scalar_ir};
use super::{Builds, machine_type, of_in_lane};
use cranelift_codegen::ir::{
    self, InstBuilder, MemFlagsData,
    condcodes::{FloatCC, IntCC},
    immediates::{Ieee32, Ieee64},
    types,
};
use cranelift_frontend::FunctionBuilder;
use quench_runtime::staged::machine::{
    Binary, Lane, MachineOperator, MachineScalar, MachineStage, Order, Relation, Unary,
};
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_float::{Float, Truncation, truncation_limits};
use quench_runtime::wasm::conversion::ScalarConversionOperator as Conversion;
use quench_runtime::wasm::float::{
    F64BinaryOperator as FloatBinary, F64UnaryOperator as FloatUnary,
};
use quench_runtime::wasm::integer::{
    I64BinaryOperator as IntegerBinary, I64UnaryOperator as IntegerUnary,
};
use std::convert::Infallible;
#[path = "scalar/stage.rs"]
mod stage;
/// The width of a 64-bit integer, which a constant's bits are compared and shifted against.
const WIDE_INTEGER_BITS: u32 = 64;

/// The integer condition of `relation`, built from the order it tests and its signedness
/// (`Relation::order`); `None` for a float relation.
fn integer_condition(relation: Relation) -> Option<IntCC> {
    let (order, false) = relation.order() else {
        return None;
    };
    let unsigned = match order {
        Order::Equal => return Some(IntCC::Equal),
        Order::NotEqual => return Some(IntCC::NotEqual),
        Order::Less => IntCC::UnsignedLessThan,
        Order::LessEqual => IntCC::UnsignedLessThanOrEqual,
        Order::Greater => IntCC::UnsignedGreaterThan,
        Order::GreaterEqual => IntCC::UnsignedGreaterThanOrEqual,
        Order::Unordered | Order::UnorderedEqual => return None,
    };
    Some(if relation.is_signed() {
        signed_of(unsigned)
    } else {
        unsigned
    })
}

/// The signed form of an unsigned order condition.
fn signed_of(unsigned: IntCC) -> IntCC {
    match unsigned {
        IntCC::UnsignedLessThan => IntCC::SignedLessThan,
        IntCC::UnsignedLessThanOrEqual => IntCC::SignedLessThanOrEqual,
        IntCC::UnsignedGreaterThan => IntCC::SignedGreaterThan,
        IntCC::UnsignedGreaterThanOrEqual => IntCC::SignedGreaterThanOrEqual,
        other => other,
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

/// The relation of each Wasm float comparison operator.
const FLOAT_RELATIONS: [(FloatBinary, Relation); 6] = [
    (FloatBinary::Equal, Relation::FloatEqual),
    (FloatBinary::NotEqual, Relation::FloatNotEqual),
    (FloatBinary::Less, Relation::FloatLess),
    (FloatBinary::Greater, Relation::FloatGreater),
    (FloatBinary::LessEqual, Relation::FloatLessEqual),
    (FloatBinary::GreaterEqual, Relation::FloatGreaterEqual),
];

/// The row of each Wasm float arithmetic operator.
const FLOAT_ROWS: [(FloatBinary, Binary); 7] = [
    (FloatBinary::Add, Binary::FloatAdd),
    (FloatBinary::Subtract, Binary::FloatSub),
    (FloatBinary::Multiply, Binary::FloatMul),
    (FloatBinary::Divide, Binary::FloatDiv),
    (FloatBinary::Minimum, Binary::FloatMin),
    (FloatBinary::Maximum, Binary::FloatMax),
    (FloatBinary::CopySign, Binary::FloatCopySign),
];

/// The row of each Wasm float unary operator.
const FLOAT_UNARIES: [(FloatUnary, Unary); 7] = [
    (FloatUnary::Absolute, Unary::FloatAbsolute),
    (FloatUnary::Negate, Unary::FloatNegate),
    (FloatUnary::Ceiling, Unary::Ceiling),
    (FloatUnary::Floor, Unary::Floor),
    (FloatUnary::Truncate, Unary::Truncate),
    (FloatUnary::Nearest, Unary::Nearest),
    (FloatUnary::SquareRoot, Unary::SquareRoot),
];

/// What `key` maps to in `table`.
fn row<K: PartialEq, R: Copy>(table: &[(K, R)], key: K) -> Option<R> {
    table
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .map(|&(_, row)| row)
}

fn constant(builder: &mut FunctionBuilder<'_>, lane: Lane, bits: i64) -> ir::Value {
    let ins = builder.ins();
    match lane {
        Lane::F32 => ins.f32const(Ieee32::with_bits(bits as u32)),
        Lane::F64 => ins.f64const(Ieee64::with_bits(bits as u64)),
        _ => ins.iconst(machine_type(lane), bits),
    }
}

fn binary(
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
        _ => bitwise(builder, operation, a, b),
    }
}

fn bitwise(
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
        _ => divide(builder, operation, a, b),
    }
}

fn divide(
    builder: &mut FunctionBuilder<'_>,
    operation: Binary,
    a: ir::Value,
    b: ir::Value,
) -> ir::Value {
    let ins = builder.ins();
    match operation {
        Binary::DivideSigned => ins.sdiv(a, b),
        Binary::DivideUnsigned => ins.udiv(a, b),
        Binary::RemainderSigned => ins.srem(a, b),
        Binary::RemainderUnsigned => ins.urem(a, b),
        _ => float_binary(builder, operation, a, b),
    }
}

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
        _ => unreachable!("an integer row"),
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
    let bits = dfg.value_type(value).bits();
    let raw = imm.bits() as u64;
    let unsigned = if bits >= WIDE_INTEGER_BITS {
        raw
    } else {
        raw & ((1u64 << bits) - 1)
    };
    let signed = if bits >= WIDE_INTEGER_BITS {
        raw as i64
    } else {
        ((unsigned << (WIDE_INTEGER_BITS - bits)) as i64) >> (WIDE_INTEGER_BITS - bits)
    };
    Some((unsigned, signed))
}

/// An integer relation between two known constants, decided while lowering: specialization
/// leaves no comparison it can answer (a cell index against a known count, a known tag).
fn decided(
    relation: Relation,
    (a_unsigned, a_signed): (u64, i64),
    (b_unsigned, b_signed): (u64, i64),
) -> Option<bool> {
    match relation {
        Relation::Equal => Some(a_unsigned == b_unsigned),
        Relation::NotEqual => Some(a_unsigned != b_unsigned),
        Relation::SignedLess
        | Relation::SignedLessEqual
        | Relation::SignedGreater
        | Relation::SignedGreaterEqual => decided_signed(relation, a_signed, b_signed),
        Relation::UnsignedLess
        | Relation::UnsignedLessEqual
        | Relation::UnsignedGreater
        | Relation::UnsignedGreaterEqual => decided_unsigned(relation, a_unsigned, b_unsigned),
        _ => None,
    }
}

/// The signed ordering `relation` decides, on the operands' signed values.
fn decided_signed(relation: Relation, a: i64, b: i64) -> Option<bool> {
    Some(match relation {
        Relation::SignedLess => a < b,
        Relation::SignedLessEqual => a <= b,
        Relation::SignedGreater => a > b,
        Relation::SignedGreaterEqual => a >= b,
        _ => return None,
    })
}

/// The unsigned ordering `relation` decides, on the operands' unsigned values.
fn decided_unsigned(relation: Relation, a: u64, b: u64) -> Option<bool> {
    Some(match relation {
        Relation::UnsignedLess => a < b,
        Relation::UnsignedLessEqual => a <= b,
        Relation::UnsignedGreater => a > b,
        Relation::UnsignedGreaterEqual => a >= b,
        _ => return None,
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
        let unsigned = if width >= WIDE_INTEGER_BITS {
            bits as u64
        } else {
            (bits as u64) & ((1u64 << width) - 1)
        };
        let signed = if width >= WIDE_INTEGER_BITS {
            bits
        } else {
            ((unsigned << (WIDE_INTEGER_BITS - width)) as i64) >> (WIDE_INTEGER_BITS - width)
        };
        if let Some(holds) = decided(relation, known, (unsigned, signed)) {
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
    let ins = builder.ins();
    match operation {
        Unary::ZeroExtend(lane) => ins.uextend(machine_type(lane), a),
        Unary::SignExtend(lane) => ins.sextend(machine_type(lane), a),
        Unary::Narrow(lane) => ins.ireduce(machine_type(lane), a),
        Unary::Promote => ins.fpromote(types::F64, a),
        Unary::Demote => ins.fdemote(types::F32, a),
        Unary::Bitcast(lane) => ins.bitcast(machine_type(lane), MemFlagsData::new(), a),
        _ => numeric(builder, operation, a),
    }
}

fn numeric(builder: &mut FunctionBuilder<'_>, operation: Unary, a: ir::Value) -> ir::Value {
    let ins = builder.ins();
    match operation {
        Unary::FromSigned(lane) => ins.fcvt_from_sint(machine_type(lane), a),
        Unary::FromUnsigned(lane) => ins.fcvt_from_uint(machine_type(lane), a),
        Unary::ToSignedSaturating(lane) => ins.fcvt_to_sint_sat(machine_type(lane), a),
        Unary::ToUnsignedSaturating(lane) => ins.fcvt_to_uint_sat(machine_type(lane), a),
        Unary::LeadingZeros => ins.clz(a),
        Unary::TrailingZeros => ins.ctz(a),
        Unary::PopulationCount => ins.popcnt(a),
        _ => float_unary(builder, operation, a),
    }
}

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
        _ => unreachable!("a conversion or bit count"),
    }
}

crate::compiled::emit_machine::for_each_builder!(MachineScalar {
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
            Binary::Mul if bits > 0 && (bits as u64).is_power_of_two() => ins.ishl_imm_s(a, bits.trailing_zeros() as i64),
            Binary::Mul => ins.imul_imm_s(a, bits),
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
});

/// The row of a conversion between a Wasm integer and float, to the lane `result`; a trapping
/// truncation's input is in range, so it converts as the saturating one does.
fn numeric_conversion(operator: Conversion, result: Lane) -> Unary {
    match operator {
        Conversion::TruncateF32SignedI32
        | Conversion::TruncateF64SignedI32
        | Conversion::TruncateF32SignedI64
        | Conversion::TruncateF64SignedI64
        | Conversion::SaturateF32SignedI32
        | Conversion::SaturateF64SignedI32
        | Conversion::SaturateF32SignedI64
        | Conversion::SaturateF64SignedI64 => Unary::ToSignedSaturating(result),
        Conversion::TruncateF32UnsignedI32
        | Conversion::TruncateF64UnsignedI32
        | Conversion::TruncateF32UnsignedI64
        | Conversion::TruncateF64UnsignedI64
        | Conversion::SaturateF32UnsignedI32
        | Conversion::SaturateF64UnsignedI32
        | Conversion::SaturateF32UnsignedI64
        | Conversion::SaturateF64UnsignedI64 => Unary::ToUnsignedSaturating(result),
        Conversion::ConvertI32SignedF32
        | Conversion::ConvertI64SignedF32
        | Conversion::ConvertI32SignedF64
        | Conversion::ConvertI64SignedF64 => Unary::FromSigned(result),
        _ => Unary::FromUnsigned(result),
    }
}

/// The row of a Wasm conversion, to the lane `result`.
fn conversion_row(operator: Conversion, result: Lane) -> Unary {
    match operator {
        Conversion::WrapI64 => Unary::Narrow(result),
        Conversion::ExtendI32Signed => Unary::SignExtend(result),
        Conversion::ExtendI32Unsigned => Unary::ZeroExtend(result),
        Conversion::PromoteF32 => Unary::Promote,
        Conversion::DemoteF64 => Unary::Demote,
        Conversion::ReinterpretF32I32
        | Conversion::ReinterpretF64I64
        | Conversion::ReinterpretI32F32
        | Conversion::ReinterpretI64F64 => Unary::Bitcast(result),
        _ => numeric_conversion(operator, result),
    }
}
