//! The Wasm integer opcodes as data: what an opcode computes, at which width, and where its
//! operands and result go. Every tier reads this table; none names an integer opcode.

use super::wasm::{Width, binary_result, unary_result};
use super::wasm_float::{Float, is_float_comparison};
use crate::WasmType;
use crate::bytecode::{Class, Op, Register, WideInstruction};
use crate::wasm::conversion::ScalarConversionOperator;
use crate::wasm::float::{
    F32BinaryOperator, F32UnaryOperator, F64BinaryOperator as FloatBinary,
    F64UnaryOperator as FloatUnary,
};
use crate::wasm::integer::{
    I32BinaryOperator, I32UnaryOperator, I64BinaryOperator as Binary, I64UnaryOperator as Unary,
};

mod inert;
use inert::inert_classes;

/// Where an integer operation reads its operands and what it does with its value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Form {
    /// `a = b op c`.
    Register,
    /// `a = b op imm`.
    Immediate,
    /// `a = b op c`, `c` being a 16-bit constant (the selector is in `imm`).
    Short,
    /// Jumps to the target where `a op b` holds.
    Branch,
    /// Jumps to the target where `a op b` holds, `b` being a 16-bit constant.
    BranchImmediate,
}

/// An operand: a register, or a constant of the operation's width.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Operand<C = i64> {
    Register(Register),
    Constant(C),
}

impl Form {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn left(self, instruction: WideInstruction) -> Register {
        match self {
            Self::Register | Self::Immediate | Self::Short => instruction.register_b(),
            Self::Branch | Self::BranchImmediate => instruction.register_a(),
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn right(self, instruction: WideInstruction) -> Operand {
        match self {
            Self::Register => Operand::Register(instruction.register_c()),
            Self::Immediate => Operand::Constant(i64::from(instruction.imm() as i32)),
            Self::Short => Operand::Constant(i64::from(instruction.c() as i16)),
            Self::Branch => Operand::Register(instruction.register_b()),
            Self::BranchImmediate => Operand::Constant(i64::from(instruction.b() as i16)),
        }
    }

    /// Whether the value is a jump condition, not a register.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn branches(self) -> bool {
        matches!(self, Self::Branch | Self::BranchImmediate)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WasmOperation {
    Binary {
        operator: Binary,
        width: Width,
        form: Form,
    },
    Unary {
        operator: Unary,
        width: Width,
    },
    /// `a = b op c` on floats; a comparison yields an i32 flag.
    FloatBinary {
        operator: FloatBinary,
        float: Float,
    },
    /// `a = op b` on a float.
    FloatUnary {
        operator: FloatUnary,
        float: Float,
    },
    /// `a = op b`, a conversion between scalar types.
    Convert {
        operator: ScalarConversionOperator,
    },
    /// `a = (b >> c) & imm` on i32: a bit-field extract.
    BitField,
    /// `a = b + c` on i32, jumping where the sum is nonzero.
    AddBranch,
    /// Jumps where the i32 `a` is nonzero (or zero).
    Test {
        nonzero: bool,
    },
}

/// An i32 binary operation, widened to the i64 operator of the same name.
#[cfg_attr(not(quench_unoptimized), inline(always))]
const fn i32_binary(operator: I32BinaryOperator, form: Form) -> WasmOperation {
    WasmOperation::Binary {
        operator: operator.widen(),
        width: Width::I32,
        form,
    }
}

impl WasmOperation {
    /// Whether `op` is a raw form: its operands are the registers' words as they are, with no
    /// tag checks.
    pub(crate) const fn is_raw(op: Op) -> bool {
        matches!(
            op.class(),
            Class::WasmI64BinaryRaw
                | Class::WasmI64BinaryImmediateRaw
                | Class::WasmI64UnaryRaw
                | Class::WasmFloatBinary64Raw
                | Class::WasmFloatUnary64Raw
        )
    }

    /// The integer operation `op` is, with `tag` its operator selector where the opcode takes one.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn of(op: Op, tag: u32) -> Option<Self> {
        if let Some(operator) = I32BinaryOperator::from_register_op(op) {
            return Some(i32_binary(operator, Form::Register));
        }
        if let Some(operator) = I32BinaryOperator::from_immediate_op(op) {
            return Some(i32_binary(operator, Form::Immediate));
        }
        if let Some(operator) = I32BinaryOperator::from_jump_op(op) {
            return Some(i32_binary(operator, Form::Branch));
        }
        if let Some(operator) = I32BinaryOperator::from_immediate_jump_op(op) {
            return Some(i32_binary(operator, Form::BranchImmediate));
        }
        Self::of_class(op.class(), tag)
    }

    /// The operation a class names, with `tag` its operator selector where the class takes one: the one
    /// classification of the integer and float classes. A class no operation names is `None` (`inert_classes!`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    const fn of_class(class: Class, tag: u32) -> Option<Self> {
        match class {
            Class::WasmFloatBinary32
            | Class::WasmFloatBinary64
            | Class::WasmFloatBinary64Raw
            | Class::WasmFloatUnary32
            | Class::WasmFloatUnary64
            | Class::WasmFloatUnary64Raw => Self::float_of_class(class, tag),
            Class::WasmScalarConvert => Self::convert(tag),
            Class::WasmI64Binary
            | Class::WasmI64BinaryRaw
            | Class::WasmI64BinaryImmediate
            | Class::WasmI64BinaryImmediateRaw
            | Class::WasmI64Unary
            | Class::WasmI64UnaryRaw
            | Class::WasmI32Unary => Self::integer_of_class(class, tag),
            Class::WasmI32ShiftRightUnsignedAnd => Some(Self::BitField),
            Class::WasmI32AddJump => Some(Self::AddBranch),
            Class::WasmJumpI32NonZero => Some(Self::Test { nonzero: true }),
            Class::WasmJumpI32Zero => Some(Self::Test { nonzero: false }),
            Class::IteratorCall | Class::CloseScope | Class::CountedLoop | inert_classes!() => None,
        }
    }

    /// The float operation of a float class; `of_class` routes only the float classes here.
    const fn float_of_class(class: Class, tag: u32) -> Option<Self> {
        match class {
            Class::WasmFloatBinary32 => Self::float_binary_32(tag),
            Class::WasmFloatBinary64 | Class::WasmFloatBinary64Raw => Self::float_binary_64(tag),
            Class::WasmFloatUnary32 => Self::float_unary_32(tag),
            Class::WasmFloatUnary64 | Class::WasmFloatUnary64Raw => Self::float_unary_64(tag),
            _ => None,
        }
    }

    /// The integer operation of an integer class; `of_class` routes only those classes here.
    const fn integer_of_class(class: Class, tag: u32) -> Option<Self> {
        match class {
            Class::WasmI64Binary | Class::WasmI64BinaryRaw => {
                Self::selected_binary(Form::Register, tag)
            }
            Class::WasmI64BinaryImmediate | Class::WasmI64BinaryImmediateRaw => {
                Self::selected_binary(Form::Short, tag)
            }
            Class::WasmI64Unary | Class::WasmI64UnaryRaw => Self::unary_64(tag),
            Class::WasmI32Unary => Self::unary_32(tag),
            _ => None,
        }
    }

    /// The 32-bit float binary operation a selector names.
    #[inline]
    const fn float_binary_32(tag: u32) -> Option<Self> {
        match F32BinaryOperator::from_tag(tag) {
            Some(operator) => Some(Self::FloatBinary { operator: operator.widen(), float: Float::F32 }),
            None => None,
        }
    }

    /// The 64-bit float binary operation a selector names.
    #[inline]
    const fn float_binary_64(tag: u32) -> Option<Self> {
        match FloatBinary::from_tag(tag) {
            Some(operator) => Some(Self::FloatBinary { operator, float: Float::F64 }),
            None => None,
        }
    }

    /// The 32-bit float unary operation a selector names.
    #[inline]
    const fn float_unary_32(tag: u32) -> Option<Self> {
        match F32UnaryOperator::from_tag(tag) {
            Some(operator) => Some(Self::FloatUnary { operator: operator.widen(), float: Float::F32 }),
            None => None,
        }
    }

    /// The 64-bit float unary operation a selector names.
    #[inline]
    const fn float_unary_64(tag: u32) -> Option<Self> {
        match FloatUnary::from_tag(tag) {
            Some(operator) => Some(Self::FloatUnary { operator, float: Float::F64 }),
            None => None,
        }
    }

    /// The scalar conversion a selector names.
    #[inline]
    const fn convert(tag: u32) -> Option<Self> {
        match ScalarConversionOperator::from_tag(tag) {
            Some(operator) => Some(Self::Convert { operator }),
            None => None,
        }
    }

    /// The 64-bit integer unary operation a selector names.
    #[inline]
    const fn unary_64(tag: u32) -> Option<Self> {
        match Unary::from_tag(tag) {
            Some(operator) => Some(Self::Unary { operator, width: Width::I64 }),
            None => None,
        }
    }

    /// The 32-bit integer unary operation a selector names.
    #[inline]
    const fn unary_32(tag: u32) -> Option<Self> {
        match I32UnaryOperator::from_tag(tag) {
            Some(operator) => Some(Self::Unary { operator: operator.widen(), width: Width::I32 }),
            None => None,
        }
    }

    /// The 64-bit binary operation of a selector, with a register or a short immediate right operand.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    const fn selected_binary(form: Form, tag: u32) -> Option<Self> {
        match Binary::from_tag(tag) {
            Some(operator) => Some(Self::Binary { operator, width: Width::I64, form }),
            None => None,
        }
    }

    /// The type its operands have.
    pub fn operand_type(self) -> WasmType {
        match self {
            Self::Binary { width, .. } | Self::Unary { width, .. } => width.ty(),
            Self::BitField | Self::AddBranch | Self::Test { .. } => WasmType::I32,
            Self::FloatBinary { float, .. } | Self::FloatUnary { float, .. } => float.ty(),
            Self::Convert { operator } => operator.source_type(),
        }
    }

    /// The type of the value it computes.
    pub fn result_type(self) -> WasmType {
        match self {
            Self::Binary {
                operator, width, ..
            } => binary_result(operator, width).ty(),
            Self::Unary { operator, width } => unary_result(operator, width).ty(),
            Self::BitField | Self::AddBranch | Self::Test { .. } => WasmType::I32,
            Self::FloatBinary { operator, .. } if is_float_comparison(operator) => WasmType::I32,
            Self::FloatBinary { float, .. } | Self::FloatUnary { float, .. } => float.ty(),
            Self::Convert { operator } => operator.result_type(),
        }
    }

    /// The registers it reads: the left operand, and the right where that is a register.
    pub fn reads(self, instruction: WideInstruction) -> (Register, Option<Register>) {
        match self {
            Self::Binary { form, .. } => match form.right(instruction) {
                Operand::Register(register) => (form.left(instruction), Some(register)),
                Operand::Constant(_) => (form.left(instruction), None),
            },
            Self::FloatBinary { .. } => (instruction.register_b(), Some(instruction.register_c())),
            Self::Test { .. } => (instruction.register_a(), None),
            Self::Unary { .. } | Self::FloatUnary { .. } | Self::Convert { .. } |
            Self::BitField { .. } | Self::AddBranch { .. } => (instruction.register_b(), None),
        }
    }

    /// Whether it defines register `a`: a comparison that only jumps does not.
    pub const fn writes(self) -> bool {
        !matches!(self, Self::Test { .. })
            && !matches!(self, Self::Binary { form, .. } if form.branches())
    }

    /// Whether it ends the block with a jump on its value.
    pub const fn jumps(self) -> bool {
        matches!(self, Self::AddBranch) || !self.writes()
    }
}
