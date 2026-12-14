//! The Wasm operator layer of the scalar family (`MachineStage`): each operator is a staged rule over the
//! machine's primitives (`staged::scalar_stage_rules`, `staged::emitted_words`). The float rows an operator maps
//! to are chosen here, from the tables of `scalar.rs`, and passed to the rules as data.
use cranelift_codegen::ir;
use super::of_in_lane;
use crate::builder::Builder;
use crate::types::scalar_ir;
use quench_runtime::staged::machine::{Binary, Lane, Machine, MachineStage, Relation, Unary};
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_float::{Float, Truncation};
use quench_runtime::wasm::conversion::ScalarConversionOperator as Conversion;
use quench_runtime::wasm::float::{F64BinaryOperator as FloatBinary, F64UnaryOperator as FloatUnary};
use quench_runtime::wasm::integer::{I64BinaryOperator as IntegerBinary, I64UnaryOperator as IntegerUnary};
use std::convert::Infallible;
use quench_runtime::staged::{emitted_words as words, scalar_stage_rules as rules};


impl Machine for Builder<'_> {
    type Word = ir::Value;

    fn operate(
        &mut self,
        operator: IntegerBinary,
        _width: Width,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        rules::operate(self, operator, left, right)
    }

    fn convert(&mut self, operator: Conversion, value: ir::Value) -> ir::Value {
        let result = of_in_lane(scalar_ir(operator.result_type()));
        words::unary(self, conversion_row(operator, result), value)
    }
}

impl MachineStage for Builder<'_> {
    type Exit = Infallible;

    fn constant(&mut self, width: Width, value: i64) -> ir::Value {
        words::constant(self, width.into(), value)
    }

    fn operate_unary(
        &mut self,
        operator: IntegerUnary,
        _width: Width,
        value: ir::Value,
    ) -> ir::Value {
        rules::operate_unary(self, operator, value)
    }

    fn operate_float(
        &mut self,
        operator: FloatBinary,
        _: Float,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        match row(&FLOAT_RELATIONS, operator) {
            Some(relation) => rules::comparison(self, relation, left, right),
            None => {
                let operation = row(&FLOAT_ROWS, operator).expect("a float arithmetic operator");
                words::binary(self, operation, left, right)
            }
        }
    }

    fn operate_float_unary(
        &mut self,
        operator: FloatUnary,
        _: Float,
        value: ir::Value,
    ) -> ir::Value {
        let operation = row(&FLOAT_UNARIES, operator).expect("a float unary operator");
        words::unary(self, operation, value)
    }

    fn float_unordered(&mut self, _: Float, left: ir::Value, right: ir::Value) -> ir::Value {
        rules::comparison(self, Relation::FloatUnordered, left, right)
    }

    fn float_constant(&mut self, float: Float, bits: u64) -> ir::Value {
        words::constant(self, float.into(), bits as i64)
    }

    fn select(&mut self, flag: ir::Value, taken: ir::Value, other: ir::Value) -> ir::Value {
        words::select(self, flag, taken, other)
    }

    fn truncation_overflows(&mut self, truncation: Truncation, value: ir::Value) -> ir::Value {
        rules::truncation_overflows(self, truncation, value)
    }

    fn trap_when(
        &mut self,
        flag: ir::Value,
        trap: quench_runtime::WasmTrap,
    ) -> Result<(), Infallible> {
        self.trap_if(flag, trap);
        Ok(())
    }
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
