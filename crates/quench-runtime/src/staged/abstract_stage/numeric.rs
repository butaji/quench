//! The abstract stage's Number operations: on constants, the interpreter's own operation
//! (`Concrete`'s `NumericStage`, so the two cannot drift apart); on int32 words, the interval of
//! `typed_ir::IntRange` through the rows' own operator tables; on any other binary64, every word.

use super::super::Concrete;
use super::super::numeric::{Domain, NumericStage};
use super::{AbstractCond, AbstractValue, AbstractWord};
use crate::typed_ir::{ExactRanges, IntRange, Reals};
use crate::vm::operations::{
    NumberArithmetic, NumberArithmeticStage, NumberBitwise, NumberRelation, NumberRelationStage,
};

/// The interpreter's stage, for operations on constants: no heap is read by a Number operation.
fn concrete() -> Concrete {
    Concrete::new()
}

/// The int32s an int32 value may hold: what its word's low 32 bits allow, met with its signed range.
pub fn int_range(value: AbstractValue) -> IntRange {
    let word = word_ints(value.word);
    word.intersect(value.ints).unwrap_or(word)
}

/// The int32 value of every int32 in `range`.
pub fn int_value(range: IntRange) -> AbstractValue {
    match range.fits_int32() {
        true => AbstractValue {
            ints: range,
            ..AbstractValue::plain(int_word(range))
        },
        false => AbstractValue::plain(int_word(range)),
    }
}

/// The int32 an int32 word's low 32 bits may hold.
fn word_ints(word: AbstractWord) -> IntRange {
    let low = word.low32();
    let sign = u64::from(u32::MAX >> 1);
    let (from, to) = (low.low(), low.high());
    if to <= sign {
        IntRange {
            min: from as i64,
            max: to as i64,
        }
    } else if from > sign {
        IntRange {
            min: i64::from(from as u32 as i32),
            max: i64::from(to as u32 as i32),
        }
    } else {
        IntRange::FULL
    }
}

/// The int32 word of every int32 in `range`.
pub fn int_word(range: IntRange) -> AbstractWord {
    if !range.fits_int32() {
        return AbstractWord::width(u32::BITS);
    }
    let bits = |value: i64| u64::from(value as i32 as u32);
    match (range.min >= 0, range.max < 0) {
        (true, _) | (_, true) => AbstractWord::interval(bits(range.min), bits(range.max)),
        _ => AbstractWord::width(u32::BITS),
    }
}

/// A binary64 operation of one word: exact on a constant, every word otherwise.
pub(super) fn float_unary_word(a: AbstractValue, operation: impl Fn(u64) -> u64) -> AbstractValue {
    match a.word.as_constant() {
        Some(bits) => AbstractValue::constant(operation(bits)),
        None => AbstractValue::TOP,
    }
}

/// A Number operation of one word: exact on a constant (the interpreter's), else on its Numbers.
fn number_unary(
    a: AbstractValue,
    operation: impl Fn(u64) -> u64,
    reals: impl Fn(Reals) -> Reals,
) -> AbstractValue {
    match a.word.as_constant() {
        Some(bits) => AbstractValue::constant(operation(bits)),
        None => AbstractValue::number(reals(a.reals())),
    }
}

/// `operation` of two words on `Concrete` where both are constants.
fn both_constant<T>(
    a: AbstractValue,
    b: AbstractValue,
    operation: impl Fn(&mut Concrete, u64, u64) -> T,
) -> Option<T> {
    Some(operation(
        &mut concrete(),
        a.word.as_constant()?,
        b.word.as_constant()?,
    ))
}

/// The interval stage of the rows' operator tables: a relation of two int32 intervals decides where
/// it holds on every pair or on none, and a sum, difference or product is the interval where no
/// pair overflows int32.
struct Intervals;

crate::projection!(Intervals => Emit);

impl NumberRelationStage<IntRange> for Intervals {
    type Output = AbstractCond;
    fn equal(&mut self, a: IntRange, b: IntRange) -> AbstractCond {
        AbstractCond::decided(a.min == a.max && a == b, a.max < b.min || b.max < a.min)
    }
    fn not_equal(&mut self, a: IntRange, b: IntRange) -> AbstractCond {
        self.equal(a, b).not()
    }
    fn less_than(&mut self, a: IntRange, b: IntRange) -> AbstractCond {
        AbstractCond::decided(a.max < b.min, a.min >= b.max)
    }
    fn less_equal(&mut self, a: IntRange, b: IntRange) -> AbstractCond {
        self.less_than(b, a).not()
    }
    fn greater_than(&mut self, a: IntRange, b: IntRange) -> AbstractCond {
        self.less_than(b, a)
    }
    fn greater_equal(&mut self, a: IntRange, b: IntRange) -> AbstractCond {
        self.less_than(a, b).not()
    }
}

impl crate::staged::abstract_frame::AbstractFrame {
    /// An exact integer expression can feed another counted loop. Prove
    /// the result range before selecting the integer row. Integral floats
    /// alone do not imply Lua integer arithmetic.
    pub(in crate::staged) fn exact_arithmetic(&self, decoded: crate::staged::NumberOperation) -> crate::staged::NumberOperation {
        use crate::staged::{ArithmeticMode, NumberOperation};
        let integer = |operand| {
            let ty = self.operand_slot(operand)?.ty;
            ty.int_range().filter(IntRange::fits_int32)
        };
        if let NumberOperation::Arithmetic(op) = decoded
            && op.mode == ArithmeticMode::Exact
            && op.operation.integral()
            && let (Some(a), Some(b)) = (integer(op.left), integer(op.right))
            && op.operation.apply(&mut Intervals, a, b).is_some()
        {
            return decoded.by_facts(|_| true, None);
        }
        decoded
    }
}

impl NumberArithmeticStage<IntRange> for Intervals {
    type Output = Option<IntRange>;
    fn add(&mut self, a: IntRange, b: IntRange) -> Option<IntRange> {
        ExactRanges.add(a, b).filter(IntRange::fits_int32)
    }
    fn subtract(&mut self, a: IntRange, b: IntRange) -> Option<IntRange> {
        ExactRanges.subtract(a, b).filter(IntRange::fits_int32)
    }
    fn multiply(&mut self, a: IntRange, b: IntRange) -> Option<IntRange> {
        ExactRanges.multiply(a, b).filter(IntRange::fits_int32)
    }
    fn divide(&mut self, _: IntRange, _: IntRange) -> Option<IntRange> {
        unreachable!("division has a binary64 result")
    }
}

impl NumberRelationStage<Reals> for Intervals {
    type Output = AbstractCond;
    fn equal(&mut self, a: Reals, b: Reals) -> AbstractCond {
        AbstractCond::of_option(a.equal(b))
    }
    fn not_equal(&mut self, a: Reals, b: Reals) -> AbstractCond {
        self.equal(a, b).not()
    }
    fn less_than(&mut self, a: Reals, b: Reals) -> AbstractCond {
        AbstractCond::of_option(a.less_than(b))
    }
    fn less_equal(&mut self, a: Reals, b: Reals) -> AbstractCond {
        AbstractCond::of_option(a.less_equal(b))
    }
    fn greater_than(&mut self, a: Reals, b: Reals) -> AbstractCond {
        self.less_than(b, a)
    }
    fn greater_equal(&mut self, a: Reals, b: Reals) -> AbstractCond {
        self.less_equal(b, a)
    }
}

impl NumberArithmeticStage<Reals> for Intervals {
    type Output = Reals;
    fn add(&mut self, a: Reals, b: Reals) -> Reals {
        a + b
    }
    fn subtract(&mut self, a: Reals, b: Reals) -> Reals {
        a.subtract(b)
    }
    fn multiply(&mut self, a: Reals, b: Reals) -> Reals {
        a.multiply(b)
    }
    fn divide(&mut self, a: Reals, b: Reals) -> Reals {
        a.divide(b)
    }
}

impl NumericStage for super::Abstract {
    fn relation(
        &mut self,
        relation: NumberRelation,
        domain: Domain,
        left: AbstractValue,
        right: AbstractValue,
    ) -> AbstractCond {
        self.pending = None;
        if let Some(known) = both_constant(left, right, |stage, a, b| {
            stage.relation(relation, domain, a, b)
        }) {
            return AbstractCond::of(known);
        }
        let cond = match domain {
            Domain::Int32 => relation.apply(&mut Intervals, int_range(left), int_range(right)),
            Domain::Float64 => relation.apply(&mut Intervals, left.reals(), right.reals()),
        };
        self.pending = (cond == AbstractCond::Unknown).then_some(super::refine::Pending {
            relation,
            int32: matches!(domain, Domain::Int32),
            holds: true,
            words: [left, right],
        });
        cond
    }
    fn float_arithmetic(
        &mut self,
        operation: NumberArithmetic,
        left: AbstractValue,
        right: AbstractValue,
    ) -> AbstractValue {
        both_constant(left, right, |stage, a, b| {
            stage.float_arithmetic(operation, a, b)
        })
        .map_or_else(
            || AbstractValue::number(operation.apply(&mut Intervals, left.reals(), right.reals())),
            AbstractValue::constant,
        )
    }
    fn float_negate(&mut self, value: AbstractValue) -> AbstractValue {
        number_unary(value, |bits| concrete().float_negate(bits), Reals::negate)
    }
    fn float_eq(&mut self, left: AbstractValue, right: AbstractValue) -> AbstractCond {
        both_constant(left, right, |stage, a, b| stage.float_eq(a, b)).map_or_else(
            || AbstractCond::of_option(left.reals().equal(right.reals())),
            AbstractCond::of,
        )
    }
    fn int_arithmetic(
        &mut self,
        operation: NumberArithmetic,
        left: AbstractValue,
        right: AbstractValue,
    ) -> (AbstractValue, AbstractCond) {
        if let Some((word, overflowed)) = both_constant(left, right, |stage, a, b| {
            stage.int_arithmetic(operation, a, b)
        }) {
            return (AbstractValue::constant(word), AbstractCond::of(overflowed));
        }
        match operation.apply(&mut Intervals, int_range(left), int_range(right)) {
            Some(range) => (int_value(range), AbstractCond::False),
            None if self.speculate && counter_step(operation, left, right) => {
                self.speculated = true;
                (int_value(IntRange::FULL), AbstractCond::False)
            }
            None => (
                AbstractValue::plain(AbstractWord::width(u32::BITS)),
                AbstractCond::Unknown,
            ),
        }
    }
    fn float_remainder(&mut self, left: AbstractValue, right: AbstractValue) -> AbstractValue {
        both_constant(left, right, |stage, a, b| stage.float_remainder(a, b)).map_or_else(
            || AbstractValue::number(left.reals().remainder(right.reals())),
            AbstractValue::constant,
        )
    }
    fn integral_remainder(
        &mut self,
        left: AbstractValue,
        right: AbstractValue,
    ) -> (AbstractValue, AbstractCond) {
        both_constant(left, right, |stage, a, b| stage.integral_remainder(a, b)).map_or(
            (AbstractValue::TOP, AbstractCond::Unknown),
            |(word, missed)| (AbstractValue::constant(word), AbstractCond::of(missed)),
        )
    }
    fn int_remainder(&mut self, left: AbstractValue, right: AbstractValue) -> AbstractValue {
        both_constant(left, right, |stage, a, b| stage.int_remainder(a, b)).map_or_else(
            || int_value(remainder_range(int_range(left), int_range(right))),
            AbstractValue::constant,
        )
    }
    fn float_unary(
        &mut self,
        operation: super::super::math::FloatUnary,
        value: AbstractValue,
    ) -> AbstractValue {
        match (
            value.word.as_constant(),
            super::math_reals::unary(operation, value.reals()),
        ) {
            (None, Some(reals)) => AbstractValue::number(reals),
            _ => float_unary_word(value, |bits| concrete().float_unary(operation, bits)),
        }
    }
    fn float_extreme(
        &mut self,
        maximum: bool,
        left: AbstractValue,
        right: AbstractValue,
    ) -> AbstractValue {
        both_constant(left, right, |stage, a, b| {
            stage.float_extreme(maximum, a, b)
        })
        .map_or_else(
            || {
                AbstractValue::number(super::math_reals::extreme(
                    maximum,
                    left.reals(),
                    right.reals(),
                ))
            },
            AbstractValue::constant,
        )
    }
    fn int_multiply(&mut self, left: AbstractValue, right: AbstractValue) -> AbstractValue {
        both_constant(left, right, |stage, a, b| stage.int_multiply(a, b)).map_or_else(
            || AbstractValue::plain(AbstractWord::width(u32::BITS)),
            AbstractValue::constant,
        )
    }
    fn int_leading_zeros(&mut self, value: AbstractValue) -> AbstractValue {
        match value.word.as_constant() {
            Some(bits) => AbstractValue::constant(concrete().int_leading_zeros(bits)),
            None => AbstractValue::plain(AbstractWord::interval(0, u64::from(u32::BITS))),
        }
    }
    fn i32_constant(&mut self, value: i32) -> AbstractValue {
        AbstractValue::constant(u64::from(value as u32))
    }
    fn f64_constant(&mut self, value: f64) -> AbstractValue {
        AbstractValue::constant(value.to_bits())
    }
    fn narrow(&mut self, value: AbstractValue) -> AbstractValue {
        AbstractValue::plain(value.word.low32())
    }
    fn i32_to_f64(&mut self, value: AbstractValue) -> AbstractValue {
        let range = int_range(value);
        number_unary(
            value,
            |bits| concrete().i32_to_f64(bits),
            |_| Reals::of_ints(range),
        )
    }
    fn u32_to_f64(&mut self, value: AbstractValue) -> AbstractValue {
        let low = value.word.low32();
        let range = IntRange {
            min: low.low() as i64,
            max: low.high() as i64,
        };
        number_unary(
            value,
            |bits| concrete().u32_to_f64(bits),
            |_| Reals::of_ints(range),
        )
    }
    fn to_int32(&mut self, number: AbstractValue, _miss: ()) -> Option<AbstractValue> {
        Some(match number.word.as_constant() {
            Some(bits) => AbstractValue::constant(concrete().to_int32(bits, ())?),
            None => number.reals().truncated().map_or_else(
                || AbstractValue::plain(AbstractWord::width(u32::BITS)),
                int_value,
            ),
        })
    }
    /// The bits of an int32 operation are the low 32 bits of the word operation on the
    /// zero-extended words: `and`, `or` and `xor` take the word domain's own transfer.
    fn int_bitwise(
        &mut self,
        operation: NumberBitwise,
        left: AbstractValue,
        right: AbstractValue,
    ) -> AbstractValue {
        if let Some(word) = both_constant(left, right, |stage, a, b| {
            stage.int_bitwise(operation, a, b)
        }) {
            return AbstractValue::constant(word);
        }
        let (a, b) = (left.word.low32(), right.word.low32());
        AbstractValue::plain(match operation {
            NumberBitwise::And => a.and(b),
            NumberBitwise::Or => a.or(b),
            NumberBitwise::Xor => a.xor(b),
            shift @ (NumberBitwise::ShiftLeft | NumberBitwise::ShiftRight | NumberBitwise::ShiftRightUnsigned) => {
                shifted(shift, a, b)
            }
        })
    }
    fn i32_is_zero(&mut self, value: AbstractValue) -> AbstractCond {
        value.word.low32().eq(AbstractWord::constant(0))
    }
    fn i32_is_negative(&mut self, value: AbstractValue) -> AbstractCond {
        let range = int_range(value);
        AbstractCond::decided(range.max < 0, range.min >= 0)
    }
    fn both(&mut self, a: AbstractCond, b: AbstractCond) -> AbstractCond {
        self.pending = None;
        a.and(b)
    }
    fn either(&mut self, a: AbstractCond, b: AbstractCond) -> AbstractCond {
        self.pending = None;
        a.or(b)
    }
    fn cond_word(&mut self, cond: AbstractCond) -> AbstractValue {
        match cond.known() {
            Some(known) => AbstractValue::constant(u64::from(known)),
            None => AbstractValue::plain(AbstractWord::interval(0, 1)),
        }
    }
    fn guard_false(&mut self, cond: AbstractCond, _miss: ()) -> Option<()> {
        self.missable |= cond.known().is_none();
        (cond != AbstractCond::True).then_some(())
    }
}

/// The bits of an int32 shift of `a` by the count `count` holds (modulo 32, as the operator takes
/// it): a constant count shifts the word domain; any other count may give any bits.
fn shifted(shift: NumberBitwise, a: AbstractWord, count: AbstractWord) -> AbstractWord {
    let Some(count) = count.as_constant() else {
        return AbstractWord::width(u32::BITS);
    };
    let count = (count as u32) & (u32::BITS - 1);
    match shift {
        NumberBitwise::ShiftRight => a.sar32(count),
        NumberBitwise::ShiftRightUnsigned => a >> AbstractWord::constant(u64::from(count)),
        NumberBitwise::And { .. } | NumberBitwise::Or { .. } | NumberBitwise::Xor { .. } |
        NumberBitwise::ShiftLeft { .. } => a.shift_left(count).low32(),
    }
}

/// The int32s a truncated remainder of a dividend in `dividend` by a nonzero divisor in `divisor`
/// may be: the dividend's sign, below the divisor's largest magnitude and within the dividend's.
fn remainder_range(dividend: IntRange, divisor: IntRange) -> IntRange {
    let below = divisor
        .min
        .unsigned_abs()
        .max(divisor.max.unsigned_abs())
        .saturating_sub(1);
    let reach = |bound: i64| (bound.unsigned_abs().min(below)) as i64;
    IntRange {
        min: match dividend.min < 0 {
            true => -reach(dividend.min),
            false => 0,
        },
        max: match dividend.max > 0 {
            true => reach(dividend.max),
            false => 0,
        },
    }
}

/// Whether `left operation right` is a counter step: an add or subtract of the int32 constant 1
/// or -1 (an `i++`, an `i = i - 1`), the one int32 operation whose overflow a speculating solve
/// assumes away (`Abstract::speculate`).
fn counter_step(operation: NumberArithmetic, left: AbstractValue, right: AbstractValue) -> bool {
    let unit = |value: AbstractValue| {
        value
            .word
            .as_constant()
            .is_some_and(|word| matches!(word as u32 as i32, 1 | -1))
    };
    operation.is_additive() && (unit(left) || unit(right))
}
