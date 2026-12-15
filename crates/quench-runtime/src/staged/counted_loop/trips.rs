//! An ascending 1..limit loop whose induction variable has no observer.
//! Store the count in two unboxed halves of the private loop window.
use super::*;
use crate::staged::host_rows::{NumberOr, spelling};
use crate::staged::lifetime::{Alloc, Region};
use crate::staged::steps::{Row, seq};
use crate::wasm::conversion::ScalarConversionOperator as Convert;

impl Window {
    pub(in crate::staged) fn halves(self) -> [Register; 2] {
        [self.counter(), self.step()]
    }

    pub(in crate::staged) fn registers(self) -> std::ops::Range<Register> {
        self.counter()..self.counter() + crate::bytecode::LOOP_WINDOW_LEN
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Trips {
    pub(in crate::staged) row: NumberOr,
    pub(in crate::staged) spelling: Option<(Register, Alloc<Region>)>,
}

struct Limit(NumberOr);
struct Output<W>(Option<W>);

impl<W: Copy> Output<W> {
    fn observe<const FLOAT: bool, S: NumericStage<Word = W>>(&self, stage: &mut S, word: W) {
        if let Some(buffer) = self.0 {
            spelling::write::<FLOAT, _>(stage, buffer, word);
        }
    }
}

struct Remaining<W>(W);

impl<S: NumericStage> Row<S> for Limit {
    type Input = S::Word;
    type Output = Remaining<S::Word>;
    type Effects = Output<S::Word>;

    fn run(&self, s: &mut S, text: S::Word, out: &mut Self::Effects) -> Self::Output {
        // Lua rounds positive limits down and clips to the integer maximum.
        // Keep the integer arm exact, including wrapped hexadecimal integers.
        let limit = self.0.fold(
            s,
            text,
            |s, bits| {
                out.observe::<true, _>(s, bits);
                let float = s.f64_from_bits(bits);
                s.convert(Convert::SaturateF64SignedI64, float)
            },
            |s, integer| {
                out.observe::<false, _>(s, integer);
                integer
            },
        );
        let negative = s.ugt_imm(limit, i64::MAX as u64);
        let zero = s.constant(0);
        Remaining(s.select(negative, zero, limit))
    }
}

struct Decrement;
struct Halves;

impl<S: NumericStage> Row<S> for Decrement {
    type Input = [S::Word; 2];
    type Output = Remaining<S::Word>;
    type Effects = Output<S::Word>;

    fn run(&self, s: &mut S, [lo, hi]: Self::Input, _: &mut Self::Effects) -> Self::Output {
        let lo = s.convert(Convert::ExtendI32Unsigned, lo);
        let hi = s.convert(Convert::ExtendI32Unsigned, hi);
        let high = s.mul_imm(hi, 1u64 << u32::BITS);
        let old = s.or(high, lo);
        let one = s.constant(1);
        Remaining(s.sub(old, one))
    }
}

impl<S: NumericStage> Row<S> for Halves {
    type Input = Remaining<S::Word>;
    type Output = ([S::Word; 2], S::Cond);
    type Effects = Output<S::Word>;

    fn run(&self, s: &mut S, Remaining(count): Self::Input, _: &mut Self::Effects) -> Self::Output {
        let high = s.shr_imm(count, u64::from(u32::BITS));
        let parts = [count, high].map(|part| s.convert(Convert::WrapI64, part));
        (parts, s.ne_imm(count, 0u64))
    }
}

impl Trips {
    pub(in crate::staged) fn control<S: NumericStage, F: NumericFrame<S>>(
        self,
        s: &mut S,
        f: &mut F,
        phase: LoopPhase,
        base: Register,
    ) -> Step<S::Word, F::Control> {
        let window = Window(base);
        let mut read = |reg| f.operand_word(s, Operand::register(reg));
        let (parts, more) = match phase {
            LoopPhase::Prep => {
                let Some(text) = read(window.limit()) else {
                    return Step::Unresolved;
                };
                let mut out = Output(None);
                if let Some((dst, proof)) = self.spelling {
                    let Some(buffer) = f.activation_bytes(s, proof, spelling::BYTES) else {
                        return Step::Unresolved;
                    };
                    out.0 = Some(buffer);
                    f.write(s, dst, buffer, f.fact(window.limit()));
                }
                seq(Limit(self.row), Halves).run(s, text, &mut out)
            }
            LoopPhase::Step => {
                let (Some(lo), Some(hi)) = (read(window.counter()), read(window.step())) else {
                    return Step::Unresolved;
                };
                seq(Decrement, Halves).run(s, [lo, hi], &mut Output(None))
            }
        };
        for (reg, word) in window.halves().into_iter().zip(parts) {
            f.write(s, reg, word, f.int_fact());
        }
        let taken = match phase {
            LoopPhase::Prep => s.not(more),
            LoopPhase::Step => more,
        };
        Step::Control(f.branch(s, taken))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composed_step_borrows_across_the_word_boundary() {
        let mut stage = crate::staged::Concrete::new(std::ptr::null());
        for n in [1, 2, 1u64 << u32::BITS, (1u64 << 53) + 1, i64::MAX as u64] {
            let (parts, _) = Halves.run(&mut stage, Remaining(n), &mut Output(None));
            let actual = seq(Decrement, Halves).run(&mut stage, parts, &mut Output(None));
            let expected = Halves.run(&mut stage, Remaining(n - 1), &mut Output(None));
            assert_eq!(actual, expected);
        }
    }
}
