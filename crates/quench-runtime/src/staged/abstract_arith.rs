//! The abstract frame's arithmetic: its operands as the rows read them, and the VM's general
//! operators where the words leave a row (`ArithFrame::general_binary`): the type each operator
//! answers, and the release of an object operand, whose conversion to a primitive may run code
//! the solve does not see (`valueOf`, `toString`).

use super::abstract_frame::AbstractFrame;
use super::abstract_stage::{Abstract, AbstractValue};
use super::abstract_word::AbstractCond;
use super::{Float64, GeneralBinary, Int32, IntFact, IntOf, NumberFact, NumberOf, NumericUpdate};
use crate::ValueType;
use crate::bytecode::{Operand, Register};
use crate::typed_ir::{IntRange, Reals, Type};
use crate::vm::operations::{binary_operator as op, unary_operator as unary};

/// A Number or a BigInt: what an arithmetic operator answers on primitives.
fn numeric() -> Type {
    Type::NUMBER.join(Type::language(ValueType::BigInt))
}

/// Whether no value of `ty` is of the language type `kind`.
fn lacks(ty: Type, kind: ValueType) -> bool {
    ty.retain_languages(Type::language(kind).language_bits().unwrap_or(0)) == Type::languages(0)
}

/// What the VM's binary `operator` answers on operands of the primitive types `left` and `right`
/// (`Type::ANY` for an object whose conversion the solve does not see).
fn binary_type(operator: u32, [left, right]: [Type; 2]) -> Type {
    let string = Type::language(ValueType::String);
    match operator {
        op::Equality..=op::GreaterEqualThan | op::In | op::Instanceof => {
            Type::language(ValueType::Boolean)
        }
        op::Addition if left.is_subtype(Type::NUMBER) && right.is_subtype(Type::NUMBER) => {
            Type::NUMBER
        }
        // A string operand makes `+` a concatenation, whatever the other converts to.
        op::Addition if left.is_subtype(string) || right.is_subtype(string) => string,
        op::Addition if !lacks(left, ValueType::String) || !lacks(right, ValueType::String) => numeric().join(string),
        op::ShiftRightZeroFill => Type::NUMBER,
        // ToNumeric of a primitive other than a BigInt is a Number, and a BigInt beside a Number raises: where either
        // operand is no BigInt, any value the operator answers is a Number (`+` of operands no string among them too).
        _ if lacks(left, ValueType::BigInt) || lacks(right, ValueType::BigInt) => Type::NUMBER,
        _ => numeric(),
    }
}

/// What the VM's unary `operator` (an oxc `UnaryOperator`) answers: `!` and `delete` a Boolean,
/// `typeof` a String, `void` `undefined`, `+` a Number, `-` and `~` a Number or a BigInt.
fn unary_type(operator: u32) -> Type {
    match operator {
        unary::UnaryNegation | unary::BitwiseNot => numeric(),
        unary::UnaryPlus => Type::NUMBER,
        unary::LogicalNot | unary::Delete => Type::language(ValueType::Boolean),
        unary::Typeof => Type::language(ValueType::String),
        _ => Type::language(ValueType::Undefined),
    }
}

impl AbstractFrame {
    /// The VM's binary operator on the abstract frame: its type, with its operands released where
    /// the operator converts them (every operator but `===`, `!==`, `in`, `instanceof`, and `==` or
    /// `!=` of two values neither a primitive the other converts to).
    #[cold]
    fn operated(&mut self, stage: &mut Abstract, binary: GeneralBinary) -> (AbstractValue, Type) {
        let operands = [binary.left, binary.right].map(|operand| {
            self.operand_slot(operand)
                .unwrap_or(super::abstract_frame::Slot::ANY)
        });
        let identity = |ty: Type| ty.is_subtype(objects().join(Type::NULLISH));
        let converts = match binary.operator {
            op::StrictEquality | op::StrictInequality | op::In | op::Instanceof => false,
            op::Equality | op::Inequality => {
                !(identity(operands[0].ty) && identity(operands[1].ty))
            }
            _ => true,
        };
        // A Date converts by its realm `valueOf` to its time value, unless `+` converts it by its
        // `toString`.
        let hinted = binary.operator != op::Addition;
        let types = operands.map(|operand| match converts && hinted && stage.time_value(operand) {
            true => Type::NUMBER,
            false => operand.ty,
        });
        if converts {
            stage.converted(
                operands
                    .into_iter()
                    .zip(types)
                    .filter(|(operand, ty)| operand.ty == *ty)
                    .map(|(operand, _)| operand),
            );
        }
        let types = types.map(|ty| match ty.is_subtype(Type::IMMEDIATE.join(Type::language(ValueType::String))) {
            true => ty,
            false => Type::ANY,
        });
        (AbstractValue::TOP, binary_type(binary.operator, types))
    }
}

/// An object or a function.
fn objects() -> Type {
    Type::language(ValueType::Object).join(Type::language(ValueType::Function))
}

impl Abstract {
    /// Whether every value `slot` holds is a Date record whose conversion to a Number is the realm's
    /// `valueOf`, reading its time value and running no guest code: its sites each hold a time value
    /// (`TIME_VALUE`, a Number) and its `valueOf` reads a realm native that answers it.
    #[cold]
    pub(super) fn time_value(&mut self, slot: super::abstract_frame::Slot) -> bool {
        if !slot.ty.is_subtype(Type::language(ValueType::Object)) || slot.value.word.is_bottom() {
            return false;
        }
        let held = self.named_load(slot, super::abstract_objects::TIME_VALUE);
        if !held.ty.is_subtype(Type::NUMBER) || held.ty == Type::NEVER {
            return false;
        }
        let method = self.named_load(slot, self.objects.value_of);
        self.natives(method)
            .is_some_and(|natives| natives.iter().all(|native| native.answers_time_value()))
    }

    /// Whether every value `slot` holds is a Date record of the program that code the solve does
    /// not see never held: a record holding only its time value (`TIME_VALUE`), which every
    /// conversion of it to a Number reads (`time_value`), or the solve released it.
    pub fn dates(&self, slot: super::abstract_frame::Slot) -> bool {
        let sites = self.sites(slot.value);
        slot.ty != Type::NEVER
            && slot.ty.is_subtype(Type::language(ValueType::Object))
            && !sites.is_empty()
            && sites.iter().all(|&site| {
                self.objects.definite.contains(&(site, super::abstract_objects::TIME_VALUE))
                    && !self.objects.released.contains(&site)
            })
    }

    /// Values a conversion to a primitive reads: an object among them may run its `valueOf` or
    /// `toString`, code the solve does not see, so it is released.
    #[cold]
    pub(super) fn converted(
        &mut self,
        values: impl IntoIterator<Item = super::abstract_frame::Slot>,
    ) {
        let primitive =
            |ty: Type| ty.is_subtype(Type::IMMEDIATE.join(Type::language(ValueType::String)));
        let objects: Vec<_> = values
            .into_iter()
            .filter(|slot| !primitive(slot.ty))
            .collect();
        self.release(objects);
    }
}

impl super::ArithFrame<Abstract> for AbstractFrame {
    fn general_operators(&self) -> bool {
        true
    }
    fn general_binary(
        &mut self,
        stage: &mut Abstract,
        binary: GeneralBinary,
    ) -> Option<(AbstractValue, Type)> {
        Some(self.operated(stage, binary))
    }
    fn general_decision(
        &mut self,
        stage: &mut Abstract,
        binary: GeneralBinary,
    ) -> Option<(AbstractValue, Type)> {
        self.operated(stage, binary);
        Some((AbstractValue::TOP, Type::language(ValueType::Boolean)))
    }
    fn general_update(
        &mut self,
        stage: &mut Abstract,
        _update: NumericUpdate,
        source: Register,
    ) -> Option<(AbstractValue, Type)> {
        let operand = self.slot(source);
        stage.converted([operand]);
        Some((AbstractValue::TOP, numeric()))
    }
    fn general_unary(
        &mut self,
        stage: &mut Abstract,
        operator: u32,
        source: Register,
    ) -> Option<(AbstractValue, Type)> {
        let operand = self.slot(source);
        let ty = unary_type(operator);
        if ty != Type::language(ValueType::Boolean) && ty != Type::language(ValueType::String) {
            stage.converted([operand]);
        }
        Some((AbstractValue::TOP, ty))
    }
    fn int_operand(
        &mut self,
        stage: &mut Abstract,
        operand: Operand,
        _miss: (),
    ) -> Option<IntOf<Abstract>> {
        let slot = self.operand_in(stage, operand)?;
        let int = Int32::by_fact(slot.value, IntFact::of_type(slot.ty.machine())?);
        self.read_number(operand, slot.value);
        Some(int)
    }
    /// An int32 register holds its machine int word, so the int it holds is what `int_operand` reads.
    fn held_int(&mut self, stage: &mut Abstract, operand: Operand) -> Option<IntOf<Abstract>> {
        self.int_operand(stage, operand, ())
    }
    fn number_operand(
        &mut self,
        stage: &mut Abstract,
        operand: Operand,
        _miss: (),
    ) -> Option<NumberOf<Abstract>> {
        let slot = self.operand_in(stage, operand)?;
        if slot.ty.is_int32() {
            let int = Int32::by_fact(slot.value, IntFact::of_type(Type::INT32)?);
            let mut word = Float64::of_int(stage, int).word();
            word.reals = Reals::of_ints(slot.ty.int_range().unwrap_or(IntRange::FULL));
            self.read_number(operand, word);
            return Some(Float64::by_fact(word, NumberFact::float64_home()));
        }
        let number = Float64::by_fact(slot.value, NumberFact::of_type(slot.ty)?);
        self.read_number(operand, slot.value);
        Some(number)
    }
    /// A constant operand's value, read as a compared operand too (its word is the stage's own).
    fn constant_operand(&mut self, operand: Operand) -> Option<crate::Value> {
        let constant = self.pooled(operand)?;
        self.read_number(operand, AbstractValue::TOP);
        Some(constant.value)
    }
    /// ToInt32 of a Number operand: an int32 as it is, a binary64 by the stage's truncation.
    fn int32_operand(
        &mut self,
        stage: &mut Abstract,
        operand: Operand,
        miss: (),
    ) -> Option<IntOf<Abstract>> {
        let slot = self.operand_in(stage, operand)?;
        if slot.ty.is_int32() {
            return self.int_operand(stage, operand, miss);
        }
        let number = slot.ty.is_subtype(Type::NUMBER).then_some(slot.value)?;
        let word = super::NumericStage::to_int32(stage, number, miss)?;
        Some(Int32::by_fact(word, IntFact::int32_home()))
    }
    fn prove_number(&mut self, _stage: &mut Abstract, register: Register, _miss: ()) -> Option<()> {
        self.slot(register)
            .ty
            .is_subtype(Type::NUMBER)
            .then_some(())
    }
    fn miss(&self) {}
    fn int_fact(&self) -> Type {
        Type::INT32
    }
    fn number_fact(&self) -> Type {
        Type::NUMBER
    }
    /// Two numbers compare in int32 where both are, else in binary64.
    fn static_operands(
        &mut self,
        _stage: &mut Abstract,
        [left, right]: [Operand; 2],
    ) -> Option<super::compare::PairFact> {
        let (left, right) = (self.operand_slot(left)?.ty, self.operand_slot(right)?.ty);
        match (
            left.is_int32() && right.is_int32(),
            left.is_subtype(Type::NUMBER) && right.is_subtype(Type::NUMBER),
        ) {
            (true, _) => Some(super::compare::PairFact::Number(super::Domain::Int32)),
            (_, true) => Some(super::compare::PairFact::Number(super::Domain::Float64)),
            _ if number_and_absent(left, right) => Some(super::compare::PairFact::Absent),
            _ => None,
        }
    }
    /// A number is never `null` or `undefined`, strictly or loosely: the pair of a number and an
    /// absent value is unequal by its types.
    #[cfg(not(stencil_build))]
    fn absent_equal(
        &mut self,
        _stage: &mut Abstract,
        [left, right]: [Operand; 2],
        _strict: bool,
    ) -> Option<AbstractCond> {
        let (left, right) = (self.operand_slot(left)?.ty, self.operand_slot(right)?.ty);
        number_and_absent(left, right).then_some(AbstractCond::False)
    }
}

/// Whether one of two types is a number and the other `null` or `undefined`.
fn number_and_absent(left: Type, right: Type) -> bool {
    let number = |ty: Type| ty.is_int32() || ty.is_subtype(Type::NUMBER);
    let absent = |ty: Type| ty.is_subtype(Type::NULLISH);
    (number(left) && absent(right)) || (absent(left) && number(right))
}
