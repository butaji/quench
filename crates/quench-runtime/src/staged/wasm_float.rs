//! Wasm float and conversion semantics written once over `WasmStage`: the NaN rule of the
//! extrema and the traps of a truncation with the order in which it checks them. Every other
//! float operator is a stage primitive (`operate_float`, `operate_float_unary`).

use super::wasm::{WasmStage, Width};
#[cfg(not(stencil_build))]
use crate::staged::Arenas;
use crate::wasm::conversion::ScalarConversionOperator;
use crate::wasm::float::{F64BinaryOperator as FloatBinary, F64UnaryOperator as FloatUnary};
use crate::wasm::numeric::canonical_nan_bits;
use crate::{WasmTrap, WasmType};

/// The float width an operation runs at; an f32 operator is its f64 namesake at `F32`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Float {
    F32,
    F64,
}

impl Float {
    pub(crate) const fn of(ty: WasmType) -> Option<Self> {
        match ty {
            WasmType::F32 => Some(Self::F32),
            WasmType::F64 => Some(Self::F64),
            _ => None,
        }
    }

    pub const fn ty(self) -> WasmType {
        match self {
            Self::F32 => WasmType::F32,
            Self::F64 => WasmType::F64,
        }
    }

    /// The IEEE bits of the NaN every float operation produces from an unordered pair.
    #[inline]
    pub(crate) const fn canonical_nan(self) -> u64 {
        match self {
            Self::F32 => canonical_nan_bits(f32::MANTISSA_DIGITS, f32::INFINITY.to_bits() as u64),
            Self::F64 => canonical_nan_bits(f64::MANTISSA_DIGITS, f64::INFINITY.to_bits()),
        }
    }
}

/// A trapping float-to-integer conversion: the float it reads and the integers it may produce.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Truncation {
    pub float: Float,
    pub width: Width,
    pub signed: bool,
}

/// Whether `operator` compares: its result is an `I32` flag at either float width.
#[inline]
pub(crate) const fn is_float_comparison(operator: FloatBinary) -> bool {
    matches!(
        operator,
        FloatBinary::Equal
            | FloatBinary::NotEqual
            | FloatBinary::Less
            | FloatBinary::Greater
            | FloatBinary::LessEqual
            | FloatBinary::GreaterEqual
    )
}

/// `operator` on `left` and `right`: an extremum with a NaN operand is the canonical NaN. The
/// one place that rule is written.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn float_binary<S: WasmStage>(
    stage: &mut S,
    operator: FloatBinary,
    float: Float,
    left: S::Word,
    right: S::Word,
) -> S::Word {
    let value = stage.operate_float(operator, float, left, right);
    if !matches!(operator, FloatBinary::Minimum | FloatBinary::Maximum) {
        return value;
    }
    let unordered = stage.float_unordered(float, left, right);
    let nan = stage.float_constant(float, float.canonical_nan());
    stage.select(unordered, nan, value)
}

/// `operator` on `value`: a truncation to integer traps on a NaN, then outside the integers'
/// range. The one place these rules are written.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn convert<S: WasmStage>(
    stage: &mut S,
    operator: ScalarConversionOperator,
    value: S::Word,
) -> Result<S::Word, S::Exit> {
    if let Some(truncation) = operator.truncation() {
        let unordered = stage.float_unordered(truncation.float, value, value);
        stage.trap_when(unordered, WasmTrap::InvalidConversionToInteger)?;
        let overflows = stage.truncation_overflows(truncation, value);
        stage.trap_when(overflows, WasmTrap::IntegerOverflow)?;
    }
    Ok(stage.convert(operator, value))
}

/// The float operator a tag names, as `binary_operator` (`wasm::integer`): a tag outside the family
/// names no row.
#[cfg(stencil_build)]
pub(crate) const fn float_binary_operator(tag: u32) -> FloatBinary {
    match FloatBinary::from_tag(tag) {
        Some(operator) => operator,
        None => FloatBinary::Add,
    }
}

/// The float unary operator a tag names, as `float_binary_operator`.
#[cfg(stencil_build)]
pub(crate) const fn float_unary_operator(tag: u32) -> crate::wasm::float::F64UnaryOperator {
    use crate::wasm::float::F64UnaryOperator as FloatUnary;
    match FloatUnary::from_tag(tag) {
        Some(operator) => operator,
        None => FloatUnary::Absolute,
    }
}

/// The conversion a tag names. A tag outside the family names `WrapI64`, the family's first
/// conversion that is not a trapping truncation.
#[cfg(stencil_build)]
pub(crate) const fn conversion_operator(tag: u32) -> ScalarConversionOperator {
    match ScalarConversionOperator::from_tag(tag) {
        Some(operator) => operator,
        None => ScalarConversionOperator::WrapI64,
    }
}

#[path = "wasm_float/numerics.rs"]
mod numerics;
pub use numerics::*;

// The interpreter's float records as a staged operation (`Decoder::WasmFloat`): runtime only.
#[cfg(not(stencil_build))]
pub(crate) use operation::{WasmFloatOperation, step};
#[cfg(not(stencil_build))]
mod operation {
    use super::*;
    use crate::bytecode::{ImmediateLayout, Op, Register, WasmFloatRoute, WideInstruction};
    use crate::staged::machine::MachineStage;
    use crate::staged::register_frame::{Step, WasmFrame, WasmRep, wasm_operand, wasm_result};
    use crate::staged::wasm_concrete::ConcreteWasm;
    use crate::staged::wasm_operation::WasmOperation;
    use crate::staged::{Concrete, Operation};

    /// A float, conversion or select record's operation, decoded from its opcode, its operator tag
    /// and its operands. A raw f64 (`raw`) reads and writes its registers as plain machine words.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub(crate) enum WasmFloatOperation {
        /// `destination = left op right`; a comparison yields an i32 flag.
        Binary {
            destination: Register,
            left: Register,
            right: Register,
            operator: FloatBinary,
            float: Float,
            raw: bool,
        },
        /// `destination = op source` on a float.
        Unary {
            destination: Register,
            source: Register,
            operator: FloatUnary,
            float: Float,
            raw: bool,
        },
        /// `destination = op source`, a conversion between scalar types; a trap is a miss.
        Convert {
            destination: Register,
            source: Register,
            operator: ScalarConversionOperator,
        },
        /// `destination = condition != 0 ? chosen : other`, a word copy of the tagged values.
        Select {
            destination: Register,
            condition: Register,
            chosen: Register,
            other: Register,
        },
    }

    /// Whether opcode `op` is a raw f64 operator (`staged::raw_representation`): the raw and boxed forms
    /// share every rule, and differ only in the f64 representation.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    const fn raw_float(op: Op) -> bool {
        crate::staged::raw_representation(op)
    }

    /// The representation a scalar of type `ty` takes, raw where the operator is raw.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    const fn rep_of(ty: WasmType, raw: bool) -> WasmRep {
        match ty {
            WasmType::I32 | WasmType::F32 => WasmRep::Int32,
            WasmType::F64 if raw => WasmRep::RawBits64,
            _ => WasmRep::Bits64,
        }
    }

    impl WasmFloatOperation {
        /// The float operation `instruction` denotes: its operator is the tag of `WasmOperation::of`,
        /// and `WasmSelect`'s condition is the first register of its immediate pair.
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        pub(crate) fn decode(instruction: WideInstruction) -> Option<Self> {
            match instruction.op().wasm_float_route() {
                WasmFloatRoute::WasmSelect => {
                    let (condition, _) = ImmediateLayout::register_pair(instruction.imm());
                    Some(Self::Select {
                        destination: instruction.register_a(),
                        condition,
                        chosen: instruction.register_b(),
                        other: instruction.register_c(),
                    })
                }
                WasmFloatRoute::WasmScalar => Self::decode_scalar(instruction, instruction.op()),
                WasmFloatRoute::None => None,
            }
        }

        /// The float or conversion record `op` denotes: its operator is `WasmOperation::of`'s.
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn decode_scalar(instruction: WideInstruction, op: Op) -> Option<Self> {
            let (destination, b) = (instruction.register_a(), instruction.register_b());
            let raw = raw_float(op);
            Some(match WasmOperation::of(op, instruction.imm())? {
                WasmOperation::FloatBinary { operator, float } => Self::Binary {
                    destination,
                    left: b,
                    right: instruction.register_c(),
                    operator,
                    float,
                    raw,
                },
                WasmOperation::FloatUnary { operator, float } => Self::Unary {
                    destination,
                    source: b,
                    operator,
                    float,
                    raw,
                },
                WasmOperation::Convert { operator } => Self::Convert {
                    destination,
                    source: b,
                    operator,
                },
                _ => return None,
            })
        }
    }

    /// The result of an operation before it is written: its destination, word and representation.
    type Computed = (Register, u64, WasmRep);

    /// `Binary`: the operands in their representation, `float_binary`'s word (a comparison's flag).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn computed_binary<F: WasmFrame<Concrete<Arenas>>>(
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        operation: WasmFloatOperation,
    ) -> Option<Computed> {
        let WasmFloatOperation::Binary {
            destination,
            left,
            right,
            operator,
            float,
            raw,
        } = operation
        else {
            return None;
        };
        let operand = rep_of(float.ty(), raw);
        let left = wasm_operand(stage, frame, left, operand)?;
        let right = wasm_operand(stage, frame, right, operand)?;
        let word = float_binary(&mut ConcreteWasm, operator, float, left, right);
        let result = if is_float_comparison(operator) {
            WasmRep::Int32
        } else {
            operand
        };
        Some((destination, word, result))
    }

    /// `Unary`: the machine's float operator on its source.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn computed_unary<F: WasmFrame<Concrete<Arenas>>>(
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        operation: WasmFloatOperation,
    ) -> Option<Computed> {
        let WasmFloatOperation::Unary {
            destination,
            source,
            operator,
            float,
            raw,
        } = operation
        else {
            return None;
        };
        let rep = rep_of(float.ty(), raw);
        let value = wasm_operand(stage, frame, source, rep)?;
        Some((
            destination,
            ConcreteWasm.operate_float_unary(operator, float, value),
            rep,
        ))
    }

    /// `Convert`: the scalar conversion, a trap leaves at the miss edge.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn computed_convert<F: WasmFrame<Concrete<Arenas>>>(
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        operation: WasmFloatOperation,
    ) -> Option<Computed> {
        let WasmFloatOperation::Convert {
            destination,
            source,
            operator,
        } = operation
        else {
            return None;
        };
        let value = frame.wasm_read(stage, source, rep_of(operator.source_type(), false))?;
        let word = convert(&mut ConcreteWasm, operator, value).ok()?;
        Some((destination, word, rep_of(operator.result_type(), false)))
    }

    /// `Select`: the condition's word chooses between the tagged values, copied as they are.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn computed_select<F: WasmFrame<Concrete<Arenas>>>(
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        operation: WasmFloatOperation,
    ) -> Option<Computed> {
        let WasmFloatOperation::Select {
            destination,
            condition,
            chosen,
            other,
        } = operation
        else {
            return None;
        };
        let condition = frame.wasm_read(stage, condition, WasmRep::Int32)?;
        let chosen = frame.wasm_read(stage, chosen, WasmRep::Tagged)?;
        let other = frame.wasm_read(stage, other, WasmRep::Tagged)?;
        Some((
            destination,
            ConcreteWasm.select(u64::from(condition != 0), chosen, other),
            WasmRep::Tagged,
        ))
    }

    /// Run `operation` on the interpreter's frame: the Wasm rules over machine words, read and
    /// written in each operand's `WasmRep`. An operand the frame does not hold so, and a trap, leave
    /// at the miss edge (`Step::Unresolved`), where the general path decides.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn step<F: WasmFrame<Concrete<Arenas>>>(
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        operation: WasmFloatOperation,
    ) -> Step<u64, F::Control> {
        let computed = match operation {
            WasmFloatOperation::Binary { .. } => computed_binary(stage, frame, operation),
            WasmFloatOperation::Unary { .. } => computed_unary(stage, frame, operation),
            WasmFloatOperation::Convert { .. } => computed_convert(stage, frame, operation),
            WasmFloatOperation::Select { .. } => computed_select(stage, frame, operation),
        };
        let Some((destination, word, rep)) = computed else {
            return Step::Unresolved;
        };
        match wasm_result(stage, frame, destination, word, rep) {
            Some(tagged) => Step::Value(tagged),
            None => Step::Unresolved,
        }
    }

    impl<W, P> Operation<W, P> {
        /// The float operation `instruction` denotes (`Decoder::WasmFloat`).
        pub fn decode_wasm_float(instruction: WideInstruction) -> Option<Self> {
            WasmFloatOperation::decode(instruction).map(Self::WasmFloat)
        }
    }
}
