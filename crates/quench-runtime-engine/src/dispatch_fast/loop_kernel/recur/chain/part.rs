//! An integer chain's composed pair part (`Part`): a constant, an induction or a column of words.

/// A part of an integer chain's per-iteration pair `v -> v * a + b` (`Chain::run_wrap`): the same
/// word every iteration, an induction's `start + step * k`, or a column of words.
#[derive(Clone, Copy)]
pub(super) enum Part {
    Const(i32),
    Linear { start: i32, step: i32 },
    Column,
}

impl Part {
    #[inline(always)]
    pub(super) fn at(self, k: usize, column: &[i32]) -> i32 {
        match self {
            Self::Const(c) => c,
            Self::Linear { start, step } => quench_runtime::staged::int_math::int_add(
                start,
                quench_runtime::staged::int_math::int_multiply(step, k as i32),
            ),
            Self::Column => column[k],
        }
    }

    /// Writes the part's words into `column` (a column part's words are there already).
    pub(super) fn fill(self, column: &mut [i32]) {
        match self {
            Self::Const(c) => column.fill(c),
            Self::Linear { .. } => {
                for (k, o) in column.iter_mut().enumerate() {
                    *o = self.at(k, &[]);
                }
            }
            Self::Column => {}
        }
    }

    pub(super) fn neg(self, column: &mut [i32]) -> Self {
        match self {
            Self::Const(c) => Self::Const(c.wrapping_neg()),
            Self::Linear { start, step } => Self::Linear {
                start: start.wrapping_neg(),
                step: step.wrapping_neg(),
            },
            Self::Column => {
                column.iter_mut().for_each(|o| *o = o.wrapping_neg());
                Self::Column
            }
        }
    }

    pub(super) fn scale(self, c: i32, column: &mut [i32]) -> Self {
        match self {
            Self::Const(v) => Self::Const(v.wrapping_mul(c)),
            Self::Linear { start, step } => Self::Linear {
                start: start.wrapping_mul(c),
                step: step.wrapping_mul(c),
            },
            Self::Column => {
                column.iter_mut().for_each(|o| *o = o.wrapping_mul(c));
                Self::Column
            }
        }
    }

    /// `self + other`, with a column part's words in `column` (self's) and `x` (other's).
    pub(super) fn add(self, other: Self, column: &mut [i32], x: &[i32]) -> Self {
        match (self, other) {
            (Self::Const(a), Self::Const(b)) => Self::Const(a.wrapping_add(b)),
            (Self::Const(c), Self::Linear { start, step })
            | (Self::Linear { start, step }, Self::Const(c)) => Self::Linear {
                start: start.wrapping_add(c),
                step,
            },
            (
                Self::Linear {
                    start: s1,
                    step: t1,
                },
                Self::Linear {
                    start: s2,
                    step: t2,
                },
            ) => Self::Linear {
                start: s1.wrapping_add(s2),
                step: t1.wrapping_add(t2),
            },
            _ => {
                self.fill(column);
                for (k, o) in column.iter_mut().enumerate() {
                    *o = o.wrapping_add(other.at(k, x));
                }
                Self::Column
            }
        }
    }
}
