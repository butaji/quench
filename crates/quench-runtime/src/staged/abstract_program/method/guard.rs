use super::{DecodeContext, Effect, Op, Snapshot, WideInstruction};
use crate::compile::aot_facts::Blocks;

/// A decided branch is removable only when evaluating it cannot invoke
/// a conversion or an equality hook.
#[derive(Clone, Copy)]
enum Test {
    Absence,
    Integers([super::Register; 2]),
}

impl Test {
    fn decode(context: DecodeContext<'_>, ins: WideInstruction) -> Option<Self> {
        use crate::staged::{Comparison, Operation};
        if ins.op() != Op::JumpBinaryFalse { return None }
        let Operation::CompareJump { comparison, left, right, .. } = Operation::<(), ()>::decode(ins, context)? else { return None };
        match comparison {
            Comparison::Relation { .. } => Some(Self::Integers([left.register_index()?, right.register_index()?])),
            Comparison::Equality { .. } | Comparison::ValueEquality { .. } => {
                let index = left.constant_index().or_else(|| right.constant_index())?;
                let value = context.constant(usize::from(index))?.immediate()?;
                (value.is_null() || value.is_undefined()).then_some(Self::Absence)
            }
            _ => None,
        }
    }

    fn taken(self, row: &Snapshot) -> bool {
        matches!(row.effect, Some(Effect::Branch(true))) && match self {
            Self::Absence => true,
            Self::Integers([a, b]) => row.slots[a.index()].ty.is_int32() && row.slots[b.index()].ty.is_int32(),
        }
    }
}

/// The entry block, or the target reached exclusively through its guard.
/// The graph proof is prepared once. The branch decision belongs to the
/// current abstract execution and must be checked again on each visit.
#[derive(Clone, Copy)]
pub(in crate::staged) struct EntryPath(Option<Guard>);

#[derive(Clone, Copy)]
struct Guard {
    test: Test,
    branch: usize,
    target: usize,
}

impl EntryPath {
    #[cold]
    pub(in crate::staged) fn guarded(blocks: &Blocks, code: &[WideInstruction], context: DecodeContext<'_>) -> Option<Self> {
        let branch = blocks.ranges.first()?.end.checked_sub(1)?;
        let test = Test::decode(context, code[branch])?;
        let target = code[branch].jump_target() as usize;
        if target <= branch { return None }
        let block = *blocks.block_of.get(target)?;
        if blocks.targets.iter().skip(1).any(|edges| edges.contains(&block) || edges.contains(&0)) { return None }
        Some(Self(Some(Guard { test, branch, target })))
    }

    pub(in crate::staged) fn at(block_start: usize, guarded: Option<Self>) -> Option<Self> {
        if block_start == 0 { return Some(Self(None)) }
        guarded.filter(|path| path.0.is_some_and(|guard| guard.target == block_start))
    }

    pub(super) fn prefix(self, end: usize, rows: &[Option<Snapshot>]) -> Option<impl Iterator<Item = usize>> {
        let (before, after) = match self.0 {
            None => (end, end),
            Some(Guard { test, branch, target }) => {
                if !test.taken(rows[branch].as_ref()?) { return None }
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
        if let Some(test) = Test::decode(context, ins)
            && ins.jump_target() as usize > pc
            && rows[pc].as_ref().is_some_and(|row| test.taken(row)) {
            next = ins.jump_target() as usize;
            return false
        }
        true
    }
}
