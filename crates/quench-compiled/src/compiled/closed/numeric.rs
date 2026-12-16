//! The Number answers of a closed frame (`staged::NumericFrame`) and the Number row of an operation (`number`).
use quench_edge::{Held, Pinned};
use super::frame::ClosedFrame;
use super::*;

impl<H: Homes> staged::ArithFrame<Emit<'_, '_>> for ClosedFrame<'_, '_, H> {
    type Number = staged::Proven<ir::Value>;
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
        stage: &mut Emit<'_, '_>,
        _operator: u32,
        _source: Register,
    ) -> Option<(ir::Value, Rep)> {
        self.host_word(stage)
    }

    /// The operator's value the caller computed at the program's edge (`ClosedPlans::host`).
    fn general_binary(&mut self, stage: &mut Emit<'_, '_>, _binary: staged::GeneralBinary) -> Option<(ir::Value, Rep)> {
        self.host_word(stage)
    }

    /// The decision the caller made at the program's edge (`ClosedPlans::host`).
    fn general_decision(&mut self, stage: &mut Emit<'_, '_>, _binary: staged::GeneralBinary) -> Option<(ir::Value, Rep)> {
        self.host_word(stage)
    }

    /// An int32 register as itself; an int32-or-absent word (`ValueLayout::ABSENT_INT32`) as its low half, with the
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
    /// booleans by their words: the pair's facts decide it (`staged::compare::pair_fact`).
    fn static_operands(
        &mut self,
        stage: &mut Emit<'_, '_>,
        [left, right]: [Operand; 2],
    ) -> Option<staged::compare::PairFact> {
        use staged::compare::PairFact;
        let words = [left, right];
        let (_, left) = self.operand(stage, left)?;
        let (_, right) = self.operand(stage, right)?;
        if self.pointer_pair(words, [left, right]) {
            return Some(PairFact::Pointer);
        }
        let absent_equal = self.plans.absence == Absence::Equal;
        staged::compare::pair_fact(pair_held(left), pair_held(right), absent_equal)
    }
    /// The words of a pointer pair: a closed text word or an absence sentinel, compared by identity and, where neither
    /// is nullish, by contents (`text_contents_equal`); a Number-or-absent word against a sentinel is `Sentinel`.
    fn pointer_words(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operands: [Operand; 2],
    ) -> Option<staged::compare::PointerWords<ir::Value>> {
        let pair = [self.operand(stage, operands[0])?, self.operand(stage, operands[1])?];
        // The pointer-pair proof allows a numeric word only opposite a nullish operand. Its sentinel is encoded in
        // the numeric domain.
        if let [(number, rep @ (Rep::Optional | Rep::MaybeNumber)), (missing, Rep::Word)]
            | [(missing, Rep::Word), (number, rep @ (Rep::Optional | Rep::MaybeNumber))] = pair
        {
            let maybe = rep == Rep::MaybeNumber;
            return Some(staged::compare::PointerWords::Sentinel { number, maybe, missing });
        }
        let words = pair.map(|(word, _)| word);
        let nullish = operands.iter().any(|&op| self.word_type(op).is_some_and(|ty| ty.is_subtype(Type::NULLISH)));
        Some(staged::compare::PointerWords::Words { words, nullish })
    }

    /// The contents comparison of two text addresses (`Homes::text_contents_equal`).
    fn text_contents_equal(&mut self, stage: &mut Emit<'_, '_>, words: [ir::Value; 2]) -> Option<ir::Value> {
        self.homes.text_contents_equal(stage.builder, words)
    }

    /// Two numbers that may be absent, each as the binary64 that keeps `null` apart; where either is a
    /// Number-or-undefined binary64, whose Numbers may be NaN, both as that binary64 (`maybe`). The Number readings
    /// are the closed frame's; the equality rule is `closed_words::absent_equal`'s.
    fn absent_words(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operands: [Operand; 2],
    ) -> Option<([ir::Value; 2], bool)> {
        let pair = [self.operand(stage, operands[0])?, self.operand(stage, operands[1])?];
        let maybe = pair.iter().any(|&(_, rep)| rep == Rep::MaybeNumber);
        let [left, right] = if maybe {
            pair.map(|(word, rep)| convert(stage.builder, word, rep, Rep::MaybeNumber).ok())
        } else {
            pair.map(|(word, rep)| {
                let distinct = staged::closed_numbers::Reading::Distinct;
                Some(staged::closed_numbers::number_of(stage.machine(), word, number_held(rep)?, distinct))
            })
        };
        Some(([left?, right?], maybe))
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
            (word, Rep::Int32) => Some(Int32::by_fact(Held::pinned(word, Pinned::int32()))),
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
        Some(Int32::by_fact(Held::pinned(word, Pinned::int32())))
    }
    /// A Number operand by its Static fact: a binary64 as itself, an int32 widened exactly.
    fn number_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        _miss: ir::Block,
    ) -> Option<Float64<ir::Value>> {
        let (word, rep) = self.operand(stage, operand)?;
        let reading = match self.plans.absence {
            Absence::NullZero => staged::closed_numbers::Reading::Zero,
            Absence::Nan | Absence::Equal => staged::closed_numbers::Reading::Nan,
        };
        let word = match rep {
            Rep::Tagged => tagged::unbox_float(stage.builder, word),
            _ => staged::closed_numbers::number_of(stage.machine(), word, number_held(rep)?, reading),
        };
        Some(Float64::by_fact(Held::pinned(word, Pinned::float64())))
    }
    fn prove_number(
        &mut self,
        stage: &mut Emit<'_, '_>,
        register: Register,
        _miss: ir::Block,
    ) -> Option<Self::Number> {
        Some(staged::Proven::of(staged::Frame::read(self, stage, register)))
    }
    fn held_int(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<Int32<ir::Value>> {
        let (word, rep) = self.operand(stage, operand)?;
        (rep == Rep::Int32).then(|| Int32::by_fact(Held::pinned(word, Pinned::int32())))
    }
    fn miss(&self) -> ir::Block {
        self.miss
    }
    fn number_by_facts(&self, decoded: NumberOperation) -> NumberOperation {
        let proof = self.plans.truncated_sum.as_ref().map(quench_facts::held::Minted::fresh);
        decoded.by_facts(|operand| self.homes.int32_home(operand), proof)
    }
    /// The general operator is the edge's value the plan holds (`ClosedPlans::host`).
    fn general_operators(&self) -> bool {
        self.plans.host.is_some() || self.plans.text.is_some()
    }
    /// The row's tagged result (`ClosedPlans::tagged`): an int32 result is its tagged word too, so its home is the tagged one.
    fn int_fact(&self) -> Rep {
        if self.plans.tagged { Rep::Tagged } else { Rep::Int32 }
    }
    fn number_fact(&self) -> Rep {
        Rep::Float64
    }
    /// The tagged fact of a row whose result the solve proves a tagged Number (`ClosedPlans::tagged`); none elsewhere.
    fn tagged_number_fact(&self) -> Option<Rep> {
        self.plans.tagged.then_some(Rep::Tagged)
    }
    /// The operand's word in the frame's representation: a tagged row reads every Number operand as its tagged word
    /// (`convert`), so the fast int32 path tests its tag; an operand no tagged word holds leaves the fast path.
    fn operand_word(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<ir::Value> {
        let (word, rep) = self.operand(stage, operand)?;
        if self.plans.tagged {
            convert(stage.builder, word, rep, Rep::Tagged).ok()
        } else {
            Some(word)
        }
    }
}

impl<H: Homes> staged::NumericFrame<Emit<'_, '_>> for ClosedFrame<'_, '_, H> {}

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
    let plans = ClosedPlans::default();
    let mut frame = ClosedFrame {
        homes,
        miss,
        residue: false,
        plans: &plans,
        called: None,
        context: DecodeContext::EMPTY,
        emitters: super::calls::Emitters::default(),
    };
    let step = staged::numeric::step_of::<staged::numeric::kind::Any_, _, _>(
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

/// The representation a compared operand's word holds, as the pair's facts name it (`staged::compare::pair_fact`).
fn pair_held(rep: Rep) -> staged::compare::Held {
    match rep {
        Rep::Int32 => staged::compare::Held::Int32,
        Rep::Float64 => staged::compare::Held::Float64,
        Rep::Optional => staged::compare::Held::Optional,
        Rep::MaybeNumber => staged::compare::Held::MaybeNumber,
        Rep::Word => staged::compare::Held::Word,
        Rep::Byte => staged::compare::Held::Byte,
        Rep::MaybeByte | Rep::Static | Rep::Tagged => staged::compare::Held::Other,
    }
}

/// The Number representation of an operand's word, or `None` where its representation is no Number.
fn number_held(rep: Rep) -> Option<staged::closed_numbers::NumberHeld> {
    Some(match rep {
        Rep::Int32 => staged::closed_numbers::NumberHeld::Int32,
        Rep::Float64 => staged::closed_numbers::NumberHeld::Float64,
        Rep::Optional => staged::closed_numbers::NumberHeld::Optional,
        Rep::MaybeNumber => staged::closed_numbers::NumberHeld::MaybeNumber,
        Rep::Word | Rep::Byte | Rep::MaybeByte | Rep::Static | Rep::Tagged => return None,
    })
}
