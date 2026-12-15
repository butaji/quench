//! A register's slot made from what an edge proved of it: an int32 range, the binary64 Numbers it
//! may be, or only its type. These are how a tier that keeps its own facts per register hands them
//! to the product stage (`guided::GuidedFrame`), so its rows read them as the solve's.

use crate::bytecode::{Operand, WideInstruction};
use crate::staged::DecodeContext;
use crate::staged::abstract_frame::Constants;
use quench_edge::Lattice;
use super::super::abstract_stage::{AbstractValue, int_value};
use super::{Constant, Constants, Slot};
use crate::bytecode::{Operand, WideInstruction};
use crate::staged::DecodeContext;
use crate::typed_ir::{IntRange, Reals, Type};

impl Slot {
    /// Integer evidence can come from the language type or a binary64
    /// operation whose complete result interval consists of exact integers.
    pub(in crate::staged) fn integer_range(self) -> Option<IntRange> {
        if self.ty == Type::NEVER || !self.ty.is_subtype(Type::NUMBER) {
            return None;
        }
        self.ty.int_range().or_else(|| self.value.reals().int32())
    }

    /// The common machine representation of all numeric paths. A Number-or-`undefined` is an int32-or-absent word
    /// where its Number side is proved an int32, else a Number-or-undefined binary64.
    pub fn number_held(self) -> Option<crate::staged::closed_numbers::NumberHeld> {
        use crate::staged::closed_numbers::NumberHeld;
        if self.ty == Type::NEVER {
            return None;
        }
        if self.ty.is_subtype(Type::NUMBER) {
            if self.integer_range().is_some() {
                return Some(NumberHeld::Int32);
            }
            return Some(NumberHeld::Float64);
        }
        if self.ty != Type::NUMBER.join(Type::language(crate::ValueType::Undefined)) {
            return None;
        }
        Some(match self.value.reals().int32() {
            Some(_) => NumberHeld::Optional,
            None => NumberHeld::MaybeNumber,
        })
    }

    /// An int32 register in `range`: its word is the int32's bits.
    pub fn of_ints(range: IntRange) -> Self {
        Self {
            value: int_value(range),
            ty: Type::int(range),
        }
    }

    /// A binary64 register whose value is one of `reals`.
    pub fn of_reals(reals: Reals) -> Self {
        Self {
            value: AbstractValue::number(reals),
            ty: Type::NUMBER,
        }
    }

    /// A register of type `ty`, with no finer word.
    pub const fn of_type(ty: Type) -> Self {
        Self {
            value: AbstractValue::TOP,
            ty,
        }
    }
}

impl Slot {
    /// Under the nullish-or-false rule, zero, NaN, and empty text are true.
    /// A numeric payload is unboxed and cannot be tested as a tagged word.
    pub(in crate::staged) fn presence(self) -> super::AbstractCond {
        use super::AbstractCond;
        let boolean = Type::language(crate::ValueType::Boolean);
        if self.ty == Type::NEVER {
            return AbstractCond::Unknown;
        }
        if self.ty.is_subtype(Type::NULLISH) {
            return AbstractCond::False;
        }
        if self
            .ty
            .is_subtype(Type::NULLISH.join(boolean).complement_languages())
        {
            return AbstractCond::True;
        }
        if self.ty == boolean
            && let Some(bits) = self.value.word.as_constant()
        {
            return AbstractCond::of(bits != 0 && bits != crate::Value::FALSE.to_bits());
        }
        AbstractCond::Unknown
    }
}

/// The type of an unknown-typed constant that is not a number or a string: its nullish type where it is
/// one, `Type::IMMEDIATE` for any other non-heap value, and `Type::ANY` for a heap value.
fn immediate_type(value: crate::Value) -> Type {
    if value.is_null() {
        Type::language(crate::ValueType::Null)
    } else if value.is_undefined() {
        Type::language(crate::ValueType::Undefined)
    } else if value.is_heap() {
        Type::ANY
    } else {
        Type::IMMEDIATE
    }
}

/// Preserve the loaded representation. An integral binary64 still occupies a double word.
/// Only a tagged int32 proves that reading the low bits yields the integer. Other constants
/// retain their value bits and any type supplied by the decoder.
pub fn constant_word(constant: Constant) -> (AbstractValue, Type) {
    match constant.value.as_int() {
        Some(int) => (
            AbstractValue::constant(u64::from(int as u32)),
            Type::int(IntRange::singleton(int)),
        ),
        None if constant.value.as_number().is_some() => (
            AbstractValue::constant(constant.value.to_bits()),
            Type::NUMBER,
        ),
        // Keep literal identity separate from the unknown address of the text.
        None if constant
            .ty
            .is_subtype(Type::language(crate::ValueType::String)) =>
        {
            let mut text = Slot::of_type(constant.ty);
            if let Some(index) = constant.string_index {
                text.value.points = super::super::abstract_stage::Points::string(index);
            }
            (text.value, text.ty)
        }
        None => {
            let ty = match constant.ty == Type::ANY {
                true => immediate_type(constant.value),
                false => constant.ty,
            };
            (AbstractValue::constant(constant.value.to_bits()), ty)
        }
    }
}

impl Constants {
    /// Every constant operand of `code` the decode `context` types, so the rows read it as the frame
    /// holds its constant table (`ArithFrame::constant_operand`).
    #[cold]
    pub(in crate::staged) fn collect(
        code: &[WideInstruction],
        context: DecodeContext<'_>,
    ) -> Constants {
        use crate::bytecode::InstructionField;
        let mut typed = Vec::new();
        for instruction in code {
            for &field in InstructionField::ALL {
                let Some(index) = instruction
                    .operand_in(field)
                    .and_then(|op| op.constant_index())
                else {
                    continue;
                };
                let index = usize::from(index);
                if index >= typed.len() {
                    typed.resize(index + 1, None);
                }
                if typed[index].is_none() {
                    typed[index] = context.constant(index);
                }
            }
        }
        Constants(typed.into())
    }

    pub(in crate::staged) fn integer(&self, operand: Operand) -> Option<i32> {
        let index = usize::from(operand.constant_index()?);
        self.0.get(index)?.as_ref()?.immediate()?.as_int()
    }
}
