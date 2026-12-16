//! The frames a backtrack pops, as the stencil keeps them: a resume of a repeat or a choice,
//! which the shared row (`machine::resume`) runs, or the mark of a lookahead whose body failed
//! (`Machine::lookaround` pushed it).

use super::*;

impl Stencil {
    /// The entry of a resume of kind `A` (its test's kind `B`) at `pc`, from the popped frame's
    /// words; `None` for the lookahead's mark, which is no resume the machine runs.
    #[inline(always)]
    pub(crate) fn resumed<const A: u8, const B: u8>(
        pc: u32,
        first: usize,
        second: usize,
    ) -> Option<Resumed<usize, UnitTest>> {
        match A {
            RESUME_CHOICE => Some(Resumed::Choice {
                pc,
                position: second,
            }),
            RESUME_GREEDY => Some(Resumed::Greedy {
                pc,
                bound: first,
                position: second,
                back: false,
            }),
            RESUME_LAZY => Some(Resumed::Lazy {
                pc,
                test: test::<B, HOLE_FIRST>(),
                bound: first,
                position: second,
                back: false,
            }),
            RESUME_GREEDY_BACK => Some(Resumed::Greedy {
                pc,
                bound: first,
                position: second,
                back: true,
            }),
            RESUME_LAZY_BACK => Some(Resumed::Lazy {
                pc,
                test: test::<B, HOLE_FIRST>(),
                bound: first,
                position: second,
                back: true,
            }),
            _ => None,
        }
    }

    /// A lookahead's mark at `end`: its body found no match. A negative lookahead (`NEGATIVE` 1)
    /// goes on at `end` from `start`, where it began; a positive one fails (`matcher::missed_look`).
    #[inline(always)]
    pub(crate) fn look_failed<const NEGATIVE: u8>(self, end: u32, start: usize) -> Way {
        let step = matcher::missed_look((NEGATIVE != 0, end), start);
        self.finish(step, end, end)
    }
}
