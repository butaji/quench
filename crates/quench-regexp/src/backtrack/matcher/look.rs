//! The lookaround's decisions, written once over the stacks of every stage: a lookaround's body
//! runs above a mark, and its outcome keeps or undoes the entries above that mark. The stacks
//! keep their entries their own way; the operations on them are plain stack moves.
use super::super::machine::{Cursor, Step};
use super::MatchStage;

/// The stack a lookaround is decided on: plain moves of the stage's own stack, with no regexp
/// meaning in them.
pub trait LookStage: MatchStage {
    /// A position of the stack, which a lookaround's body starts above.
    type Mark: Copy;
    /// The stack's top.
    fn mark(&mut self) -> Self::Mark;
    /// Pops and undoes every entry above `mark`, and `mark` itself.
    fn undo_to(&mut self, mark: Self::Mark);
    /// Moves the restore entries above `mark` down over it, in order, and drops the rest.
    fn keep_restores(&mut self, mark: Self::Mark);
}

/// The native stages' lookaround frames: a mark is kept under its key (the look's pc, or its
/// slot), and the frame at the mark holds the position the lookaround began at.
pub trait NativeLook: LookStage {
    /// Keeps `mark` under `key`.
    fn set_look_mark(&mut self, key: u32, mark: Self::Mark);
    /// The mark kept under `key`.
    fn look_mark(&mut self, key: u32) -> Self::Mark;
    /// Pushes the frame a backtrack to the mark resumes as the body's failure, for the lookaround
    /// at `pc` that began at `position`.
    fn push_look_fail(&mut self, pc: u32, position: Self::Pos);
    /// The position the lookaround at `mark` began at.
    fn look_position(&mut self, mark: Self::Mark) -> Self::Pos;
}

/// The body of a lookaround matched above `mark`, which began at `position`: a positive one
/// keeps the restores of its body and holds at `position`; a negative one undoes the body and
/// does not hold (`None`).
#[inline(always)]
pub fn body_matched<S: LookStage>(
    stage: &mut S,
    negative: bool,
    mark: S::Mark,
    position: S::Pos,
) -> Option<S::Pos> {
    if negative {
        stage.undo_to(mark);
        return None;
    }
    stage.keep_restores(mark);
    Some(position)
}

/// `Machine::lookaround` of a native stage: the lookaround `key` runs its body above a mark,
/// which a backtrack to the body's failure resumes; matching goes on into the body.
#[inline(always)]
pub fn begin_look<S: NativeLook>(stage: &mut S, key: u32, at: Cursor<S::Pos>) -> Step<S::Pos> {
    let mark = stage.mark();
    stage.set_look_mark(key, mark);
    stage.push_look_fail(at.pc, at.position);
    Step::Continue(at.next())
}

/// `Machine::look_succeed` of a native stage: the body of the lookaround `key` matched, so it
/// holds (matching goes on at `end`) or fails (`(negative, end)`).
#[inline(always)]
pub fn end_look<S: NativeLook>(
    stage: &mut S,
    key: u32,
    (negative, end): (bool, u32),
) -> Step<S::Pos> {
    let mark = stage.look_mark(key);
    let position = stage.look_position(mark);
    match body_matched(stage, negative, mark, position) {
        Some(position) => Step::Continue(Cursor::at(end, position)),
        None => Step::Fail,
    }
}

/// The backtrack to a lookaround's mark, its body having found no match: a negative one holds,
/// going on at `end` from `position`; a positive one fails.
#[inline(always)]
pub fn missed_look<P: Copy>((negative, end): (bool, u32), position: P) -> Step<P> {
    if negative {
        Step::Continue(Cursor::at(end, position))
    } else {
        Step::Fail
    }
}
