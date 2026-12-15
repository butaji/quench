//! The abstract frame's arithmetic: its operands as the rows read them, and the VM's general
//! operators where the words leave a row (`ArithFrame::general_binary`): the type each operator
//! answers, and the release of an object operand, whose conversion to a primitive may run code
//! the solve does not see (`valueOf`, `toString`).

use super::abstract_frame::{AbstractFrame, Effect, Slot, TextPart};
use super::abstract_stage::{Abstract, AbstractValue};
use super::abstract_word::AbstractCond;
use super::{Float64, GeneralBinary, Int32, IntOf, NumberOf, NumericUpdate};
use crate::ValueType;
use crate::bytecode::{Operand, Register};
use crate::staged::abstract_half::AbstractHalf;
use crate::typed_ir::{IntRange, Lattice, Reals, Type};
use crate::vm::operations::{BINARY_OP_CONCAT, binary_operator as op, unary_operator as unary};
use quench_edge::{int32_of_type, number_of_type};

/// A Number or a BigInt: what an arithmetic operator answers on primitives.
fn numeric() -> Type {
    Type::NUMBER.join(Type::language(ValueType::BigInt))
}

/// Whether no value of `ty` is of the language type `kind`.
fn lacks(ty: Type, kind: ValueType) -> bool {
    ty.retain_languages(Type::language(kind).language_bits().unwrap_or(0)) == Type::languages(0)
}

/// Whether the ToNumeric of a value of `ty` may be a BigInt: `ty` may hold a BigInt, or an object
/// or function whose conversion to a primitive may answer one. A Number, `null`, `undefined`, a
/// Boolean, a string or a symbol never converts to a BigInt.
fn may_be_bigint(ty: Type) -> bool {
    !lacks(ty, ValueType::BigInt)
        || !lacks(ty, ValueType::Object)
        || !lacks(ty, ValueType::Function)
}

/// What a numeric operator answers on operands of `types`, one rule for every operator. A BigInt is
/// the answer only where every operand may be one: a BigInt beside a Number raises, so any other
/// operand mix answers a Number (NaN included, which is no int32 claim).
fn numeric_of(types: &[Type]) -> Type {
    if types.iter().all(|&ty| may_be_bigint(ty)) {
        numeric()
    } else {
        Type::NUMBER
    }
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
        // A string may be one operand: the answer is a string, or the numeric answer of the operands.
        op::Addition if !lacks(left, ValueType::String) || !lacks(right, ValueType::String) => {
            numeric_of(&[left, right]).join(string)
        }
        op::ShiftRightZeroFill => Type::NUMBER,
        _ => numeric_of(&[left, right]),
    }
}

/// What the VM's unary `operator` (an oxc `UnaryOperator`) answers on an operand of `operand`:
/// `!` and `delete` a Boolean, `typeof` a String, `void` `undefined`, `+` a Number, `-` and `~` a
/// Number, or a BigInt where the operand may be one.
fn unary_type(operator: u32, operand: Type) -> Type {
    match operator {
        unary::UnaryNegation | unary::BitwiseNot => numeric_of(&[operand]),
        unary::UnaryPlus => Type::NUMBER,
        unary::LogicalNot | unary::Delete => Type::language(ValueType::Boolean),
        unary::Typeof => Type::language(ValueType::String),
        _ => Type::language(ValueType::Undefined),
    }
}

/// Text and absence are represented by text addresses and reserved sentinels.
pub fn text_word(ty: Type) -> bool {
    let text = Type::language(ValueType::String).join(Type::NULLISH);
    ty != Type::NEVER && ty.is_subtype(text)
}

/// Only a guaranteed string makes addition concatenation on every path.
/// Both operands must already be primitives whose conversion is known.
fn concatenate(binary: GeneralBinary, [left, right]: [Type; 2]) -> Option<Effect> {
    let part = |operand, ty: Type| {
        if text_word(ty) {
            Some(TextPart::Text(operand))
        } else if ty != Type::NEVER && ty.is_subtype(Type::NUMBER) {
            Some(TextPart::Number(operand))
        } else if ty != Type::NEVER && ty.is_subtype(Type::NUMBER.join(Type::UNDEFINED)) {
            Some(TextPart::MaybeNumber(operand))
        } else {
            None
        }
    };
    Some(Effect::Concatenate([
        part(binary.left, left)?,
        part(binary.right, right)?,
    ]))
}

impl AbstractFrame {
    /// A singleton spelling already interned as an atom can be ordered
    /// without materializing a VM string. JS orders UTF-16 code units.
    #[cold]
    fn text_decision(&self, stage: &Abstract, binary: GeneralBinary) -> Option<bool> {
        let text = |operand| {
            let slot = self.operand_slot(operand)?;
            if slot.ty != Type::language(ValueType::String) {
                return None;
            }
            let &[index] = stage.string_indices(&slot.value)? else {
                return None;
            };
            let atom = stage.objects.string_key(index)?;
            stage.objects.names.get(atom.index())
        };
        let (a, b) = (text(binary.left)?, text(binary.right)?);
        match super::Comparison::of_operator(binary.operator) {
            super::Comparison::Relation { relation, .. } => {
                relation.of_ordering(a.encode_utf16().cmp(b.encode_utf16()))
            }
            super::Comparison::Equality { negated, .. }
            | super::Comparison::ValueEquality { negated } => Some((a == b) != negated),
            super::Comparison::Nullish { .. }
            | super::Comparison::Bitwise(_)
            | super::Comparison::Boolean { .. }
            | super::Comparison::Instanceof
            | super::Comparison::Membership
            | super::Comparison::Decided(_)
            | super::Comparison::Operator(_) => None,
        }
    }

    /// Integer spelling preserves ASCII. A generated string has no
    /// literal identity, even if both operands have known spellings.
    #[cold]
    fn ascii_part(stage: &Abstract, slot: Slot) -> bool {
        if slot.ty.is_subtype(Type::NUMBER) {
            return true;
        }
        slot.value.points == super::abstract_stage::Points::ASCII
            || stage.string_indices(&slot.value).is_some_and(|indices| {
                !indices.is_empty()
                    && indices.iter().all(|&index| {
                        stage
                            .objects
                            .string_keys
                            .get(index.index() as usize)
                            .copied()
                            .flatten()
                            .and_then(|atom| stage.objects.names.get(atom.index()))
                            .is_some_and(|text| text.is_ascii())
                    })
            })
    }

    /// The extended operator concatenates strings and numeric spellings.
    /// Only inline integers share the ordinary Number formatter. A hook
    /// on either operand may instead return an arbitrary value.
    #[cold]
    fn sequence_concat(
        &mut self,
        stage: &mut Abstract,
        binary: GeneralBinary,
        operands: [Slot; 2],
    ) -> (AbstractValue, Type) {
        let text = Type::language(ValueType::String);
        let types = operands.map(|slot| slot.ty);
        if types.contains(&Type::NEVER) {
            return (Slot::UNSET.value, Type::NEVER);
        }
        if !types
            .iter()
            .all(|ty| ty.is_subtype(text.join(Type::NUMBER)))
        {
            stage.converted(operands);
            return (AbstractValue::TOP, Type::ANY);
        }
        let mut result = AbstractValue::TOP;
        if types.iter().all(|ty| *ty == text || ty.is_int32()) {
            self.effect = concatenate(binary, types);
        }
        if operands
            .into_iter()
            .all(|part| Self::ascii_part(stage, part))
        {
            result.points = super::abstract_stage::Points::ASCII;
        }
        (result, text)
    }

    /// The VM's binary operator on the abstract frame: its type, with its operands released where
    /// the operator converts them (every operator but `===`, `!==`, `in`, `instanceof`, and `==` or
    /// `!=` of two values neither a primitive the other converts to).
    #[cold]
    fn operated(&mut self, stage: &mut Abstract, binary: GeneralBinary) -> (AbstractValue, Type) {
        let operands = [binary.left, binary.right]
            .map(|operand| self.operand_slot(operand).unwrap_or(Slot::ANY));
        if matches!(
            super::Comparison::of_operator(binary.operator),
            super::Comparison::ValueEquality { .. }
        ) {
            // The VM's equality hook takes two objects. A nil check cannot
            // invoke the hook or expose either operand to guest code.
            if operands.iter().all(|slot| !primitive(slot.ty)) {
                stage.release(operands);
            }
            return (AbstractValue::TOP, Type::language(ValueType::Boolean));
        }
        if binary.operator == BINARY_OP_CONCAT {
            return self.sequence_concat(stage, binary, operands);
        }
        let types = stage.converted_types(binary.operator, operands);
        let ty = binary_type(binary.operator, types);
        if operands
            .iter()
            .zip(types)
            .any(|(slot, ty)| ty == Type::NUMBER && !primitive(slot.ty))
        {
            self.effect = Some(Effect::TimeValue);
        }
        if binary.operator == op::Addition && ty == Type::language(ValueType::String) {
            self.effect = concatenate(binary, types);
        }
        (AbstractValue::TOP, ty)
    }
}

fn primitive(ty: Type) -> bool {
    ty.is_subtype(Type::IMMEDIATE.join(Type::language(ValueType::String)))
}

impl Abstract {
    fn converted_types(&mut self, operator: u32, operands: [Slot; 2]) -> [Type; 2] {
        let identity = |ty: Type| ty.is_subtype(objects().join(Type::NULLISH));
        let converts = match operator {
            op::StrictEquality | op::StrictInequality | op::In | op::Instanceof => false,
            op::Equality | op::Inequality => {
                !(identity(operands[0].ty) && identity(operands[1].ty))
            }
            _ => true,
        };
        // A Date converts by its realm `valueOf` to its time value, except with the
        // default hint used by addition and loose equality.
        let hinted = !matches!(operator, op::Addition | op::Equality | op::Inequality);
        let types = operands.map(
            |operand| match converts && hinted && self.time_value(operand) {
                true => Type::NUMBER,
                false => operand.ty,
            },
        );
        if converts {
            self.converted(
                operands
                    .into_iter()
                    .zip(types)
                    .filter(|(operand, ty)| operand.ty == *ty)
                    .map(|(operand, _)| operand),
            );
        }
        types.map(|ty| match primitive(ty) {
            true => ty,
            false => Type::ANY,
        })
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
    pub(super) fn time_value(&mut self, slot: Slot) -> bool {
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

    /// Without a definite time field no slot can satisfy `dates`.
    #[cold]
    pub(super) fn has_date_sites(&self) -> bool {
        self.objects
            .definite
            .iter()
            .any(|&(_, field)| field == super::abstract_objects::TIME_VALUE)
    }

    /// Whether every value `slot` holds is a Date record of the program that code the solve does
    /// not see never held: a record holding only its time value (`TIME_VALUE`), which every
    /// conversion of it to a Number reads (`time_value`), or the solve released it.
    pub(super) fn dates(&self, slot: Slot) -> bool {
        let sites = self.sites(slot.value);
        slot.ty != Type::NEVER
            && slot.ty.is_subtype(Type::language(ValueType::Object))
            && !sites.is_empty()
            && sites.iter().all(|&site| {
                self.objects
                    .definite
                    .contains(&(site, super::abstract_objects::TIME_VALUE))
                    && !self.objects.released.contains(site as usize)
            })
    }

    /// Values a conversion to a primitive reads: an object among them may run its `valueOf` or
    /// `toString`, code the solve does not see, so it is released.
    #[cold]
    pub(super) fn converted(&mut self, values: impl IntoIterator<Item = Slot>) {
        self.release(values.into_iter().filter(|slot| !primitive(slot.ty)));
    }
}

impl<T: AbstractHalf> super::ArithFrame<T> for AbstractFrame {
    type Number = super::Proven<AbstractValue>;

    fn number_by_facts(&self, decoded: super::NumberOperation) -> super::NumberOperation {
        self.exact_arithmetic(decoded)
    }

    fn general_operators(&self) -> bool {
        true
    }
    fn general_binary(
        &mut self,
        stage: &mut T,
        binary: GeneralBinary,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        Some(self.operated(stage, binary))
    }
    fn general_decision(
        &mut self,
        stage: &mut T,
        binary: GeneralBinary,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        let boolean = Type::language(ValueType::Boolean);
        if let Some(answer) = self.text_decision(stage, binary) {
            let bits = crate::Value::boolean(answer).to_bits();
            return Some((AbstractValue::constant(bits), boolean));
        }
        self.operated(stage, binary);
        Some((AbstractValue::TOP, boolean))
    }
    fn general_update(
        &mut self,
        stage: &mut T,
        _update: NumericUpdate,
        source: Register,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        let operand = self.slot(source);
        let ty = numeric_of(&[operand.ty]);
        stage.converted([operand]);
        Some((AbstractValue::TOP, ty))
    }
    fn general_unary(
        &mut self,
        stage: &mut T,
        operator: u32,
        source: Register,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        let operand = self.slot(source);
        if operator == crate::bytecode::UNARY_OP_SEQUENCE_LENGTH {
            let ty = stage.sequence_type(operand);
            let value = ty
                .int_range()
                .map_or(AbstractValue::TOP, super::abstract_stage::int_value);
            return Some((value, ty));
        }
        let ty = unary_type(operator, operand.ty);
        if operator == unary::UnaryPlus && text_word(operand.ty) {
            self.effect = Some(Effect::TextNumber(Operand::register(source)));
        }
        if ty != Type::language(ValueType::Boolean) && ty != Type::language(ValueType::String) {
            stage.converted([operand]);
        }
        Some((AbstractValue::TOP, ty))
    }
    fn int_operand(
        &mut self,
        stage: &mut T,
        operand: Operand,
        _miss: (),
    ) -> Option<IntOf<Abstract>> {
        let stage = stage.abstract_half();
        let slot = self.operand_in(stage, operand)?;
        let int = Int32::by_fact(int32_of_type(slot.ty.machine(), slot.value)?);
        self.read_number(operand, slot.value);
        Some(int)
    }
    /// An int32 register holds its machine int word, so the int it holds is what `int_operand` reads.
    fn held_int(&mut self, stage: &mut T, operand: Operand) -> Option<IntOf<Abstract>> {
        let stage = stage.abstract_half();
        self.int_operand(stage, operand, ())
    }
    fn number_operand(
        &mut self,
        stage: &mut T,
        operand: Operand,
        _miss: (),
    ) -> Option<NumberOf<Abstract>> {
        let stage = stage.abstract_half();
        let slot = self.operand_in(stage, operand)?;
        if slot.ty.is_int32() {
            let int = Int32::by_fact(int32_of_type(Type::INT32, slot.value)?);
            let mut word = Float64::of_int(stage, int).word();
            word.reals = Reals::of_ints(slot.ty.int_range().unwrap_or(IntRange::FULL));
            self.read_number(operand, word);
            return Some(Float64::of_row(word));
        }
        let number = Float64::by_fact(number_of_type(slot.ty, slot.value)?);
        self.read_number(operand, slot.value);
        Some(number)
    }
    /// A constant operand's value, read as a compared operand too (its word is the stage's own).
    fn constant_operand(&mut self, operand: Operand) -> Option<crate::Value> {
        let value = self.pooled(operand)?.immediate()?;
        self.read_number(operand, AbstractValue::TOP);
        Some(value)
    }
    /// ToInt32 of a Number operand: an int32 as it is, a binary64 by the stage's truncation.
    fn int32_operand(
        &mut self,
        stage: &mut T,
        operand: Operand,
        miss: (),
    ) -> Option<IntOf<Abstract>> {
        let stage = stage.abstract_half();
        let slot = self.operand_in(stage, operand)?;
        if slot.ty.is_int32() {
            return self.int_operand(stage, operand, miss);
        }
        let number = slot.ty.is_subtype(Type::NUMBER).then_some(slot.value)?;
        let word = super::NumericStage::to_int32(stage, number, miss)?;
        Some(Int32::of_row(word))
    }
    fn prove_number(
        &mut self,
        _stage: &mut T,
        register: Register,
        _miss: (),
    ) -> Option<Self::Number> {
        let slot = self.slot(register);
        slot.ty
            .is_subtype(Type::NUMBER)
            .then(|| super::Proven::of(slot.value))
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
        _stage: &mut T,
        [left, right]: [Operand; 2],
    ) -> Option<super::compare::PairFact> {
        comparison(self.operand_slot(left)?.ty, self.operand_slot(right)?.ty)
    }
    /// A number and a missing value differ. Two optional values can
    /// agree on either outcome, so the solve must retain both edges.
    #[cfg(not(stencil_build))]
    fn absent_equal(
        &mut self,
        _stage: &mut T,
        [left, right]: [Operand; 2],
        _strict: bool,
    ) -> Option<AbstractCond> {
        let (left, right) = (self.operand_slot(left)?.ty, self.operand_slot(right)?.ty);
        Some(if number_and_absent(left, right) {
            AbstractCond::False
        } else {
            AbstractCond::Unknown
        })
    }
}

/// Whether one of two types is a number and the other `null` or `undefined`.
fn number_and_absent(left: Type, right: Type) -> bool {
    let number = |ty: Type| ty.is_int32() || ty.is_subtype(Type::NUMBER);
    let absent = |ty: Type| ty.is_subtype(Type::NULLISH);
    (number(left) && absent(right)) || (absent(left) && number(right))
}

/// Classify only domains the abstract frame can prove without a machine home.
fn comparison_domain(ty: Type) -> super::compare::Held {
    use super::compare::Held;
    if ty.is_int32() {
        Held::Int32
    } else if ty.is_subtype(Type::NUMBER) {
        Held::Float64
    } else if ty == Type::NUMBER.join(Type::UNDEFINED) {
        Held::Optional
    } else if ty == Type::language(ValueType::Boolean) {
        Held::Byte
    } else {
        Held::Other
    }
}

/// The operand domain proved by a pair of entry facts, before any stage chooses its homes.
pub(super) fn comparison(left: Type, right: Type) -> Option<super::compare::PairFact> {
    if number_and_absent(left, right) {
        return Some(super::compare::PairFact::Absent);
    }
    // A plain number read requires a Number proof on both sides.
    // An optional operand has that proof only on its present edge.
    let domains = [left, right].map(comparison_domain);
    let optional = domains.contains(&super::compare::Held::Optional);
    super::compare::pair_fact(domains[0], domains[1], optional)
}
