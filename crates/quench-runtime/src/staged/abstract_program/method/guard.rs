use super::{DecodeContext, Effect, Op, Snapshot, WideInstruction};
use crate::compile::aot_facts::Blocks;

/// Only the selected forward edge of an equality with a literal absence
/// is silent in both languages. No object conversion or equality hook runs.
fn target(context: DecodeContext<'_>, pc: usize, ins: WideInstruction) -> Option<usize> {
    use crate::staged::{Comparison, Operation};
    if ins.op() != Op::JumpBinaryFalse { return None }
    let Operation::CompareJump { comparison, left, right, .. } = Operation::<(), ()>::decode(ins, context)? else { return None };
    if !matches!(comparison, Comparison::Equality { .. } | Comparison::ValueEquality { .. }) { return None }
    let index = left.constant_index().or_else(|| right.constant_index())?;
    let value = context.constant(usize::from(index))?.immediate()?;
    let target = ins.jump_target() as usize;
    (target > pc && (value.is_null() || value.is_undefined())).then_some(target)
}

/// The entry block, or the target reached exclusively through its guard.
/// The graph proof is prepared once. The branch decision belongs to the
/// current abstract execution and must be checked again on each visit.
#[derive(Clone, Copy)]
pub(in crate::staged) struct EntryPath(Option<Guard>);

#[derive(Clone, Copy)]
struct Guard {
    branch: usize,
    target: usize,
}

impl EntryPath {
    #[cold]
    pub(in crate::staged) fn guarded(blocks: &Blocks, code: &[WideInstruction], context: DecodeContext<'_>) -> Option<Self> {
        let branch = blocks.ranges.first()?.end.checked_sub(1)?;
        let target = target(context, branch, code[branch])?;
        let block = *blocks.block_of.get(target)?;
        if blocks.targets.iter().skip(1).any(|edges| edges.contains(&block) || edges.contains(&0)) { return None }
        Some(Self(Some(Guard { branch, target })))
    }

    pub(in crate::staged) fn at(block_start: usize, guarded: Option<Self>) -> Option<Self> {
        if block_start == 0 { return Some(Self(None)) }
        guarded.filter(|path| path.0.is_some_and(|guard| guard.target == block_start))
    }

    pub(super) fn prefix(self, end: usize, rows: &[Option<Snapshot>]) -> Option<impl Iterator<Item = usize>> {
        let (before, after) = match self.0 {
            None => (end, end),
            Some(Guard { branch, target }) => {
                if !matches!(rows[branch].as_ref()?.effect, Some(Effect::Branch(true))) { return None }
                (branch, target)
            }
        };
        Some((0..before).chain(after..end))
    }
}

/// Consume only rows on the proven path, never a syntactically skipped arm.
pub(super) fn selected<'a>(context: DecodeContext<'a>, rows: &'a [Option<Snapshot>])
    -> impl FnMut(&(usize, WideInstruction)) -> bool + 'a {
    let mut next = 0;
    move |&(pc, ins)| {
        if pc < next { return false }
        if matches!(rows[pc].as_ref().and_then(|row| row.effect), Some(Effect::Branch(true)))
            && let Some(to) = target(context, pc, ins) {
            next = to;
            return false
        }
        true
    }
}
