//! The `Machine` trait: the dynamic accesses and control flow the instructions are written over.
use super::*;

/// The dynamic accesses and the control flow of the instructions over a machine's own
/// positions and flags.
pub trait Machine: MatchStage {
    /// A static count as a position.
    fn constant(&mut self, value: usize) -> Self::Pos;
    /// The value of a register no capture has set.
    fn unset(&mut self) -> Self::Pos;
    fn load(&mut self, register: u32) -> Self::Pos;
    /// Writes a register with no restore entry.
    fn store(&mut self, register: u32, value: Self::Pos);
    /// The end of the run of units from `from` to at most `to` that pass `test`.
    fn taken_end(&mut self, test: Self::Test, from: Self::Pos, to: Self::Pos) -> Self::Pos;
    /// `position` moved on by `count` units, at most to the end; `UNBOUNDED` reaches the end.
    fn ceiling(&mut self, position: Self::Pos, count: u32) -> Self::Pos;
    /// Backtracking writes `old` back to `register`.
    fn push_restore(&mut self, register: u32, old: Self::Pos);
    /// Backtracking writes both old bounds back to `capture`.
    fn push_capture_restore(&mut self, capture: u32, start: Self::Pos, end: Self::Pos);
    /// Backtracking continues at `pc` from `position`.
    fn push_choice(&mut self, pc: u32, position: Self::Pos);
    /// A greedy repeat ending at `position`, before `pc`, may give back units down to `floor`.
    fn push_greedy(&mut self, pc: u32, floor: Self::Pos, position: Self::Pos);
    /// A lazy repeat ending at `position`, before `pc`, may take units of `test` up to `ceiling`.
    fn push_lazy(&mut self, pc: u32, test: Self::Test, ceiling: Self::Pos, position: Self::Pos);
    /// The last unit in `floor..end` that passes `test`; `None` where none does, the step then
    /// failing (an emitting machine branches to its backtracking).
    fn last_passing(
        &mut self,
        test: Self::Test,
        floor: Self::Pos,
        end: Self::Pos,
    ) -> Option<Self::Pos>;
    /// Backtracking a greedy repeat that can give back more keeps its entry, ending at `position`.
    fn keep_greedy(&mut self, pc: u32, floor: Self::Pos, position: Self::Pos);
    /// Backtracking a lazy repeat that can take more keeps its entry, ending at `position`.
    fn keep_lazy(&mut self, pc: u32, test: Self::Test, ceiling: Self::Pos, position: Self::Pos);
    /// The `index`th entry of the program's capture lists (`Program::lists`), static.
    fn listed(&mut self, index: u32) -> u32;
    /// The test of the instruction at `pc` where it takes one unit (`Inst::Unit`), static:
    /// the follower a greedy repeat gives units back to.
    fn follower(&mut self, pc: u32) -> Option<Self::Test>;
    /// The positions the body behind `GuardedSplit` guard `guard` can start at (static).
    fn guard(&mut self, guard: u32) -> Admission<Self::Test>;
    /// `Inst::Look`: the lookaround whose body follows, matching going on at `end` where it
    /// holds. The interpreter runs the body as a nested run; native code runs it inline,
    /// above a mark its `LookSucceed` or a backtrack to the mark decides at.
    fn lookaround(&mut self, look: (bool, u32), at: Cursor<Self::Pos>) -> Step<Self::Pos>;
    /// `Inst::LookSucceed`: the lookaround's body matched.
    fn look_succeed(&mut self, at: Cursor<Self::Pos>) -> Step<Self::Pos>;
    /// The step of `arm` for the interval of dispatch table `table` that holds `unit`, with
    /// the interval's branches `Program::lists[first..first + count]`; `Step::Fail` where no
    /// interval holds it. The table is static: an emitting machine branches on `unit` to an
    /// arm per interval.
    fn dispatch_on(
        &mut self,
        unit: Self::Unit,
        table: u32,
        arm: impl FnMut(&mut Self, (u32, u32)) -> Step<Self::Pos>,
    ) -> Step<Self::Pos>;
    /// Where the matches of string class `class` at `position` end (read `backward`, where
    /// those ending there start): whether there is one, and the longest, the shorter ones
    /// kept as choices at `pc` in order.
    fn class_ends(
        &mut self,
        class: u32,
        position: Self::Pos,
        backward: bool,
        pc: u32,
    ) -> (Self::Flag, Self::Pos);
    /// `then` where `flag` holds, else `otherwise`.
    fn pick(&mut self, flag: Self::Flag, then: Self::Pos, otherwise: Self::Pos) -> Self::Pos;
    /// `left + right`, which stays inside the subject.
    fn plus(&mut self, left: Self::Pos, right: Self::Pos) -> Self::Pos;
    /// `left - right`, where `right` is at most `left`.
    fn minus(&mut self, left: Self::Pos, right: Self::Pos) -> Self::Pos;
    /// `position` moved back by `count` units, at least to the start; `UNBOUNDED` reaches it.
    fn reach_back(&mut self, position: Self::Pos, count: u32) -> Self::Pos;
    /// The start of the run of units from `from` back to at least `to` that pass `test`.
    fn run_start(&mut self, test: Self::Test, from: Self::Pos, to: Self::Pos) -> Self::Pos;
    /// Whether the units of `span` (`from..to`) equal those from `at` on, compared as `flags`
    /// (ignore case, unicode); the subject holds them all.
    fn same_units(
        &mut self,
        span: (Self::Pos, Self::Pos),
        at: Self::Pos,
        flags: (bool, bool),
    ) -> Self::Flag;
    /// A backward greedy repeat that started at `position`, before `pc`, may give back units
    /// up to `ceiling`.
    fn push_greedy_back(&mut self, pc: u32, ceiling: Self::Pos, position: Self::Pos);
    /// A backward lazy repeat that started at `position`, before `pc`, may take units of
    /// `test` down to `floor`.
    fn push_lazy_back(&mut self, pc: u32, test: Self::Test, floor: Self::Pos, position: Self::Pos);
    /// `keep_greedy` of a backward repeat.
    fn keep_greedy_back(&mut self, pc: u32, ceiling: Self::Pos, position: Self::Pos);
    /// `keep_lazy` of a backward repeat.
    fn keep_lazy_back(&mut self, pc: u32, test: Self::Test, floor: Self::Pos, position: Self::Pos);
    /// Whether the run goes on: `false` where `flag` does not hold, the step then failing. An
    /// emitting machine branches to its backtracking and goes on where it holds.
    fn require(&mut self, flag: Self::Flag) -> bool;
    /// Runs `effect` where `flag` holds.
    fn when(&mut self, flag: Self::Flag, effect: impl FnOnce(&mut Self));
    /// The step of `then` where `flag` holds, else of `otherwise`.
    fn choose(
        &mut self,
        flag: Self::Flag,
        then: impl FnOnce(&mut Self) -> Step<Self::Pos>,
        otherwise: impl FnOnce(&mut Self) -> Step<Self::Pos>,
    ) -> Step<Self::Pos>;
}
