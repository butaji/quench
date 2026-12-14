//! The Number answers of a closed frame (`staged::NumericFrame`) and the Number row of an operation (`number`).
use super::frame::ClosedFrame;
use super::*;

impl<H: Homes> staged::ArithFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    /// A constant operand's value, as the caller's decode context types it (`DecodeContext::constant_at`): the row
    /// folds it as the stage's own constant (`i32_constant`, `f64_constant`), so the facts of a guard on it are exact.
    fn constant_operand(&mut self, operand: Operand) -> Option<quench_runtime::Value> {
        if operand.kind() != Some(quench_runtime::bytecode::OperandKind::Constant) {
            return None;
        }
        let constant = (self.context.constant_at?)(usize::from(operand.payload()))?;
        constant.immediate()
    }

    /// The operator's value the caller computed at the program's edge (`ClosedPlans::host`).
    fn general_unary(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        _operator: u32,
        _source: Register,
    ) -> Option<(ir::Value, Rep)> {
        self.plans.host
    }

    /// The operator's value the caller computed at the program's edge (`ClosedPlans::host`).
    fn general_binary(&mut self, _stage: &mut Emit<'_, '_>, _binary: staged::GeneralBinary) -> Option<(ir::Value, Rep)> {
        self.plans.host
    }

    /// The decision the caller made at the program's edge (`ClosedPlans::host`).
    fn general_decision(&mut self, _stage: &mut Emit<'_, '_>, _binary: staged::GeneralBinary) -> Option<(ir::Value, Rep)> {
        self.plans.host
    }

    /// An int32 register as itself; an int32-or-absent word (`closed_code::ABSENT_INT32`) as its low half, with the
    /// test that it is present.
    fn optional_int(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
    ) -> Option<(ir::Value, Option<ir::Value>)> {
        let word = self.operand(stage, operand)?;
        optional_int_of(stage, word)
    }

    /// Two direct objects or `null`s by their types (`object_or_null`): their words compare by identity.
    fn identity_typed(&mut self, _stage: &mut Emit<'_, '_>, operands: [Operand; 2]) -> bool {
        operands
            .into_iter()
            .all(|operand| self.object_or_null(operand))
    }
    /// Two numbers compare in int32 where both are, else in binary64; two addresses (or `null`) or two
    /// booleans by their words: all by the operands' Static representations.
    fn static_operands(
        &mut self,
        stage: &mut Emit<'_, '_>,
        [left, right]: [Operand; 2],
    ) -> Option<staged::compare::PairFact> {
        use staged::compare::PairFact;
        let words = [left, right];
        let (_, left) = self.operand(stage, left)?;
        let (_, right) = self.operand(stage, right)?;
        if (left, right) == (Rep::Word, Rep::Word) && self.pointer_pair(words) {
            return Some(PairFact::Pointer);
        }
        let numbers = [left, right]
            .iter()
            .all(|rep| matches!(rep, Rep::Int32 | Rep::Float64 | Rep::Optional));
        if numbers && self.plans.absence == Absence::Equal {
            return Some(PairFact::Absent);
        }
        match (left, right) {
            (Rep::Int32, Rep::Int32) => Some(PairFact::Number(staged::Domain::Int32)),
            (
                Rep::Int32 | Rep::Float64 | Rep::Optional,
                Rep::Int32 | Rep::Float64 | Rep::Optional,
            ) => Some(PairFact::Number(staged::Domain::Float64)),
            (Rep::Byte, Rep::Byte) => Some(PairFact::Boolean),
            (Rep::Word, Rep::Word) => Some(PairFact::Identity),
            _ => None,
        }
    }
    fn pointer_equal(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operands: [Operand; 2],
        strict: bool,
    ) -> Option<ir::Value> {
        self.compare_pointer(stage, operands, strict)
    }

    /// Two numbers that may be absent, each as the binary64 that keeps `null` apart (`closed_code::absent_equal`).
    fn absent_equal(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operands: [Operand; 2],
        strict: bool,
    ) -> Option<ir::Value> {
        let mut number = |operand| {
            Some(match self.operand(stage, operand)? {
                (word, Rep::Int32) => stage.i32_to_f64(word),
                (word, Rep::Float64) => word,
                (word, Rep::Optional) => closed_code::optional_as_number(stage.builder, word),
                _ => return None,
            })
        };
        let (left, right) = (number(operands[0])?, number(operands[1])?);
        Some(closed_code::absent_equal(
            stage.builder,
            [left, right],
            strict,
        ))
    }
    /// An int32 operand by its Static fact; a binary64 one is no int32 by its fact, and the row that
    /// asks for one leaves (the caller's facts named the wrong domain).
    fn int_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        _miss: ir::Block,
    ) -> Option<Int32<ir::Value>> {
        if self.plans.float {
            return None;
        }
        match self.operand(stage, operand)? {
            (word, Rep::Int32) => Some(Int32::by_fact(word, IntFact::int32_home())),
            _ => None,
        }
    }
    /// ToInt32 of an operand by its Static fact: an int32 as itself, a binary64 by the total conversion
    /// (`staged::int32::int32_of_double`), which leaves nowhere.
    fn int32_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        _miss: ir::Block,
    ) -> Option<Int32<ir::Value>> {
        let operand = self.operand(stage, operand)?;
        let word = int32_word(stage, self.plans.truncated, operand)?;
        Some(Int32::by_fact(word, IntFact::int32_home()))
    }
    /// A Number operand by its Static fact: a binary64 as itself, an int32 widened exactly.
    fn number_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        _miss: ir::Block,
    ) -> Option<Float64<ir::Value>> {
        let word = match self.operand(stage, operand)? {
            (word, Rep::Int32) => stage.i32_to_f64(word),
            (word, Rep::Float64) if self.plans.absence == Absence::NullZero => {
                closed_code::null_as_zero(stage.builder, word)
            }
            (word, Rep::Float64) => word,
            (word, Rep::Optional) if self.plans.absence == Absence::NullZero => {
                closed_code::optional_null_zero(stage.builder, word)
            }
            (word, Rep::Optional) => closed_code::optional_number(stage.builder, word),
            _ => return None,
        };
        Some(Float64::by_fact(word, NumberFact::float64_home()))
    }
    fn prove_number(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        _register: Register,
        _miss: ir::Block,
    ) -> Option<()> {
        Some(())
    }
    fn held_int(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<Int32<ir::Value>> {
        let (word, rep) = self.operand(stage, operand)?;
        (rep == Rep::Int32).then(|| Int32::by_fact(word, IntFact::int32_home()))
    }
    fn miss(&self) -> ir::Block {
        self.miss
    }
    fn number_by_facts(&self, decoded: NumberOperation) -> NumberOperation {
        decoded.by_facts(|operand| self.homes.int32_home(operand), self.plans.truncated_sum)
    }
    /// The general operator is the edge's value the plan holds (`ClosedPlans::host`).
    fn general_operators(&self) -> bool {
        self.plans.host.is_some()
    }
    /// An operand's word is the word its representation holds (a register's or a constant's).
    fn operand_word(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<ir::Value> {
        self.operand(stage, operand).map(|(word, _)| word)
    }
    fn int_fact(&self) -> Rep {
        Rep::Int32
    }
    fn number_fact(&self) -> Rep {
        Rep::Float64
    }
}

impl<H: Homes> staged::NumericFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {}

/// `operation` emitted into `builder` by its staged Number row (`staged::numeric::step`) over the caller's
/// `homes`, its word (a relation's condition, which defines no register): `Err(Residue)` where the row left or emitted a guard the facts did not decide, which the caller
/// must not keep (it declines the function, whose builder then holds a jump to a miss with no code).
pub fn number(
    builder: &mut Builder<'_>,
    homes: &mut impl Homes,
    operation: NumberOperation,
) -> Result<ir::Value, Residue> {
    let (miss, since) = miss_block(builder);
    let mut stage = Emit {
        builder: &mut *builder,
        property_values: None,
        gate: None,
        payload: None,
    };
    let mut frame = ClosedFrame {
        homes,
        miss,
        residue: false,
        plans: ClosedPlans::default(),
        called: None,
        context: DecodeContext::EMPTY,
    };
    let step = staged::numeric::step_of::<{ staged::numeric::kind::ANY }, _, _>(
        &mut stage, &mut frame, operation,
    );
    let residue = frame.residue;
    match step {
        staged::Step::Value(word) if !residue && !has_predecessor(builder, (miss, since)) => {
            Ok(word)
        }
        _ => Err(Residue),
    }
}
