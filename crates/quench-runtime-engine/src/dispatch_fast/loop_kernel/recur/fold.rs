//! The fold of a recurrence cycle that is one arithmetic node (`Fold`): its runs as fused loops, on
//! int32 words, in closed form, or over the words of its exact sum.
use super::*;
use quench_runtime::staged::int_math;

/// One recurrence folded by one arithmetic operator, maybe truncated to int32 after
/// (`(s op x) | 0`): `s = op(s, x[k])`, or `op(x[k], s)` when the recurrence is the right operand.
pub(crate) struct Fold {
    pub op: NumberArithmetic,
    pub left: bool,
    pub operand: Arg,
    pub int32: bool,
    /// The columns the chain's nodes write, where a store or a side node reads them.
    pub outs: [Option<u16>; 2],
    /// The nodes only a written register's final value reads: their last value only.
    pub lasts: [Option<u16>; 2],
    /// For `(s + i) | 0` and `(s - i) | 0` with `i` an induction (an iota node no other reader
    /// needs as a column): the iota's affine slot and node. The fold then runs on int32 words,
    /// the induction stepped in a register, and the iota's column is never written.
    pub words: Option<(u8, u16)>,
    /// For `s + x` and `s - x` (no truncation) with `x` an induction or a word DAG only the
    /// fold reads: their words, summed on integers where binary64 is exact (`run_exact`).
    pub exact: Option<Words>,
}

/// Halves the sum `n * (n - 1)` of the integers below `n` (`exact_sum`).
const SERIES_DIVISOR: i64 = 2;
/// A subtraction from a constant alternates between two values: the period of `value_after`.
const ALTERNATION_PERIOD: usize = 2;
/// Binary64's exact integer limit, 2^53: sums of integers below it are exact (`run_exact`).
const EXACT: f64 = (1u64 << f64::MANTISSA_DIGITS) as f64;

/// Whether a fold's entry value is an int32 and its induction's words, from `start` to `end`, are
/// int32s too (`Fold::run_words`).
fn words_fit(entry: f64, start: i64, end: i64) -> bool {
    f64::from(entry as i32) == entry && i32::try_from(start).is_ok() && i32::try_from(end).is_ok()
}

/// The int32 value after `len` steps of `f` from `value`, the induction `x` stepped by `step`
/// (`Fold::run_words`).
fn word_chain(
    mut value: i32,
    mut x: i32,
    step: i32,
    len: usize,
    f: impl Fn(i32, i32) -> i32,
) -> i32 {
    for _ in 0..len {
        value = f(value, x);
        x = int_math::int_add(x, step);
    }
    value
}

#[quench_macros::ext(FoldOps1)]
impl Fold {
    /// `run` on int32 words with the induction in a register; `false` (nothing done) where the
    /// recurrence is no int32 at entry or the induction leaves int32 in this chunk.
    fn run_words(
        &self,
        phis: &mut [f64],
        scratch: &mut [f64],
        len: usize,
        iotas: Iotas,
        slot: u8,
    ) -> bool {
        let (first, step) = (
            iotas.firsts[usize::from(slot)],
            iotas.steps[usize::from(slot)],
        );
        let start = first + step * iotas.done as i64;
        let end = start + step * (len as i64 - 1).max(0);
        if !words_fit(phis[0], start, end) {
            return false;
        }
        let (x, step) = (start as i32, step as i32);
        let entry = phis[0] as i32;
        let value = match (self.op, self.left) {
            (NumberArithmetic::Add, _) => word_chain(entry, x, step, len, int_math::int_add),
            (NumberArithmetic::Subtract, true) => {
                word_chain(entry, x, step, len, int_math::int_subtract)
            }
            (NumberArithmetic::Subtract, false) => {
                word_chain(entry, x, step, len, |v, x| int_math::int_subtract(x, v))
            }
            _ => return false,
        };
        if len > 0 && self.lasts != [None, None] {
            self.write_word_lasts(scratch, len, value, end as i32);
        }
        phis[0] = f64::from(value);
        true
    }

    /// The last iteration's nodes of a word chain (`run_words`): the value before it (the words'
    /// step undone), its sum and that sum's int32, written for the registers that hold them.
    fn write_word_lasts(&self, scratch: &mut [f64], len: usize, value: i32, last_x: i32) {
        let before = match (self.op, self.left) {
            (NumberArithmetic::Add, _) => int_math::int_subtract(value, last_x),
            (_, true) => int_math::int_add(value, last_x),
            _ => int_math::int_subtract(last_x, value),
        };
        let sum = if self.left {
            arith(self.op, f64::from(before), f64::from(last_x))
        } else {
            arith(self.op, f64::from(last_x), f64::from(before))
        };
        self.write_lasts(scratch, len, [sum, f64::from(value)]);
    }

    /// Writes the last iteration's values of the nodes whose final value a register holds
    /// (`lasts`), at iteration `len - 1` of the chunk.
    pub(super) fn write_lasts(&self, scratch: &mut [f64], len: usize, values: [f64; 2]) {
        for (out, result) in self.lasts.iter().zip(values) {
            if let Some(id) = out {
                scratch[usize::from(*id) * CHUNK + len - 1] = result;
            }
        }
    }

    /// `s += x` or `s -= x` with `x`'s words (`exact`) summed on i64: `false` (nothing done)
    /// where the sum might leave the integers binary64 holds exactly, or `s` is -0 under a
    /// subtraction (`-0 - 0` is -0). Every partial sum is then an exact integer, as is the
    /// binary64 sum of an exact integer and an int32.
    fn run_exact(
        &self,
        words_dag: &Words,
        phis: &mut [f64],
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
        iotas: Iotas,
    ) -> bool {
        let Arg::Col(_) = self.operand else {
            return false;
        };
        let entry = phis[0];
        let subtract = self.op == NumberArithmetic::Subtract;
        if !(entry.abs() < EXACT && entry.trunc() == entry)
            || (subtract && entry == 0.0 && entry.is_sign_negative())
        {
            return false;
        }
        let Some(sum) = self.exact_sum(words_dag, entry, scalars, scratch, len, iotas) else {
            return false;
        };
        let value = entry as i64 + if subtract { -sum } else { sum };
        // `-0 + 0` is +0, as is the integer sum's binary64.
        let result = value as f64;
        if len > 0 {
            if let Some(id) = self.lasts[0] {
                scratch[usize::from(id) * CHUNK + len - 1] = result;
            }
            phis[0] = result;
        }
        true
    }

    /// The sum of a chunk's exact words (`run_exact`): in closed form for an induction root, else
    /// summed from the word DAG; `None` where the sum might leave the integers binary64 holds.
    fn exact_sum(
        &self,
        words_dag: &Words,
        entry: f64,
        scalars: &[f64],
        scratch: &[f64],
        len: usize,
        iotas: Iotas,
    ) -> Option<i64> {
        if let Some(slot) = words_dag.root_iota() {
            let (first, step) = (
                iotas.firsts[usize::from(slot)],
                iotas.steps[usize::from(slot)],
            );
            let start = first + step * iotas.done as i64;
            let end = start + step * (len as i64 - 1).max(0);
            let magnitude = start.unsigned_abs().max(end.unsigned_abs()) as f64;
            if entry.abs() + magnitude * len as f64 >= EXACT {
                return None;
            }
            let len = len as i64;
            Some(start * len + step * (len * (len - 1) / SERIES_DIVISOR))
        } else {
            if entry.abs() + WORD_MAGNITUDE * len as f64 >= EXACT {
                return None;
            }
            words_dag.sum(scalars, scratch, len, iotas)
        }
    }

    /// `(s ± c) | 0` with `c` an int32 scalar, in closed form: the binary64 sum of two int32s is
    /// exact, so each step is the wrapping int32 sum, and `len` of them add `c * len` modulo 2^32
    /// (`c - s` alternates between two values). `false` (nothing done) where `s` is no int32.
    fn run_constant(
        &self,
        phis: &mut [f64],
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
    ) -> bool {
        let Some((entry, x)) = self.constant_entry(phis, scalars, len) else {
            return false;
        };
        let (Some(before), Some(value)) = (
            self.value_after(entry, x, len - 1),
            self.value_after(entry, x, len),
        ) else {
            return false;
        };
        if self.lasts != [None, None] {
            let sum = if self.left {
                arith(self.op, f64::from(before), f64::from(x))
            } else {
                arith(self.op, f64::from(x), f64::from(before))
            };
            self.write_lasts(scratch, len, [sum, f64::from(value)]);
        }
        phis[0] = f64::from(value);
        true
    }

    /// The entry value and the scalar's int32 of a constant fold that runs in closed form
    /// (`run_constant`), `None` where it does not apply to this chunk.
    fn constant_entry(&self, phis: &[f64], scalars: &[f64], len: usize) -> Option<(i32, i32)> {
        let Arg::Scalar(_) = self.operand else {
            return None;
        };
        if !self.int32 || self.outs != [None, None] || len == 0 {
            return None;
        }
        let entry = phis[0] as i32;
        if f64::from(entry) != phis[0] {
            return None;
        }
        let x = super::super::run::exact_int32(self.scalar(scalars))?;
        // The last step's untruncated sum keeps a -0 operand's sign (`-0 + -0` is -0).
        let negative_zero = |v: f64| v == 0.0 && v.is_sign_negative();
        if self.lasts != [None, None]
            && (negative_zero(phis[0]) || negative_zero(self.scalar(scalars)))
        {
            return None;
        }
        Some((entry, x))
    }

    /// The value after `count` steps of a constant fold from `entry` with the int32 `x`.
    fn value_after(&self, entry: i32, x: i32, count: usize) -> Option<i32> {
        Some(match (self.op, self.left) {
            (NumberArithmetic::Add, _) => {
                int_math::int_add(entry, int_math::int_multiply(x, count as i32))
            }
            (NumberArithmetic::Subtract, true) => {
                int_math::int_subtract(entry, int_math::int_multiply(x, count as i32))
            }
            (NumberArithmetic::Subtract, false) => {
                if count.is_multiple_of(ALTERNATION_PERIOD) {
                    entry
                } else {
                    int_math::int_subtract(x, entry)
                }
            }
            _ => return None,
        })
    }

    fn run(&self, phis: &mut [f64], scalars: &[f64], scratch: &mut [f64], len: usize) {
        if self.run_constant(phis, scalars, scratch, len) {
            return;
        }
        macro_rules! fold {
            ($left:expr, $int32:expr) => {
                match self.op {
                    NumberArithmetic::Add => {
                        self.fold::<$left, $int32>(phis, scalars, scratch, len, |a, b| {
                            arith(NumberArithmetic::Add, a, b)
                        })
                    }
                    NumberArithmetic::Subtract => {
                        self.fold::<$left, $int32>(phis, scalars, scratch, len, |a, b| {
                            arith(NumberArithmetic::Subtract, a, b)
                        })
                    }
                    NumberArithmetic::Multiply => {
                        self.fold::<$left, $int32>(phis, scalars, scratch, len, |a, b| {
                            arith(NumberArithmetic::Multiply, a, b)
                        })
                    }
                    NumberArithmetic::Divide => {
                        self.fold::<$left, $int32>(phis, scalars, scratch, len, |a, b| {
                            arith(NumberArithmetic::Divide, a, b)
                        })
                    }
                }
            };
        }
        match (self.left, self.int32) {
            (true, true) => fold!(true, true),
            (true, false) => fold!(true, false),
            (false, true) => fold!(false, true),
            (false, false) => fold!(false, false),
        }
    }

    #[inline(always)]
    fn fold<const LEFT: bool, const INT32: bool>(
        &self,
        phis: &mut [f64],
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
        f: impl Fn(f64, f64) -> f64,
    ) {
        let step = |value: f64, x: f64| {
            let sum = if LEFT { f(value, x) } else { f(x, value) };
            (
                sum,
                if INT32 {
                    f64::from(quench_runtime::value::number_to_i32(sum))
                } else {
                    sum
                },
            )
        };
        let (value, before) = if self.outs == [None, None] {
            self.fold_plain(&step, phis[0], scalars, scratch, len)
        } else {
            self.fold_recorded(&step, phis[0], scalars, scratch, len)
        };
        if len > 0 && self.lasts != [None, None] {
            self.write_last_step(&step, before, scalars, scratch, len);
        }
        phis[0] = value;
    }

    /// The steps of a fold that writes no column (`outs`): the value after them, and the value
    /// before the last one (`fold`).
    #[inline]
    fn fold_plain(
        &self,
        step: &impl Fn(f64, f64) -> (f64, f64),
        entry: f64,
        scalars: &[f64],
        scratch: &[f64],
        len: usize,
    ) -> (f64, f64) {
        let mut value = entry;
        let mut before = value;
        match self.operand {
            Arg::Col(n) => {
                for &x in &scratch[usize::from(n) * CHUNK..][..len] {
                    before = value;
                    value = step(value, x).1;
                }
            }
            _ => {
                let x = self.scalar(scalars);
                (0..len).for_each(|_| {
                    before = value;
                    value = step(value, x).1;
                });
            }
        }
        (value, before)
    }

    /// The steps of a fold that writes its nodes' columns (`outs`), each step's values at its
    /// iteration: the value after them, and the value before the last one (`fold`).
    #[inline]
    fn fold_recorded(
        &self,
        step: &impl Fn(f64, f64) -> (f64, f64),
        entry: f64,
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
    ) -> (f64, f64) {
        let mut value = entry;
        let mut before = value;
        for k in 0..len {
            let x = self.operand_at(scalars, scratch, k);
            let (first, last) = step(value, x);
            before = value;
            value = last;
            for (out, result) in self.outs.iter().zip([first, last]) {
                if let Some(id) = out {
                    scratch[usize::from(*id) * CHUNK + k] = result;
                }
            }
        }
        (value, before)
    }

    /// The last iteration's nodes (`lasts`), redone from the value before the last step.
    #[inline]
    fn write_last_step(
        &self,
        step: &impl Fn(f64, f64) -> (f64, f64),
        before: f64,
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
    ) {
        let x = self.operand_at(scalars, scratch, len - 1);
        let (first, last) = step(before, x);
        self.write_lasts(scratch, len, [first, last]);
    }

    /// The fold's operand at iteration `k`: its column's element, or the scalar.
    #[inline]
    fn operand_at(&self, scalars: &[f64], scratch: &[f64], k: usize) -> f64 {
        match self.operand {
            Arg::Col(n) => scratch[usize::from(n) * CHUNK + k],
            _ => self.scalar(scalars),
        }
    }

    fn scalar(&self, scalars: &[f64]) -> f64 {
        match self.operand {
            Arg::Scalar(s) => scalars[usize::from(s)],
            _ => 0.0,
        }
    }
}
