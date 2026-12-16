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

/// Below this limit no later edge can bring an older receiver state back
/// into the prefix. Every intervening transfer still needs a decision from
/// the current solve. A handler or an unsupported terminator ends the path.
#[derive(Clone, Copy)]
pub(in crate::staged) struct EntryPath(usize);

impl EntryPath {
    #[cold]
    pub(in crate::staged) fn prepare(blocks: &Blocks, code: &[WideInstruction], context: DecodeContext<'_>, handlers: bool) -> Self {
        let Some(entry) = blocks.ranges.first() else { return Self(0) };
        if handlers || Test::decode(context, code[entry.end - 1]).is_none() {
            return Self(entry.end)
        }
        let mut limit = code.len();
        for (from, targets) in blocks.targets.iter().enumerate() {
            for &to in targets {
                if to <= from { limit = limit.min(blocks.ranges[to].start); }
            }
        }
        Self(limit)
    }

    pub(in crate::staged) fn at<'a>(self, pc: usize, code: &'a [WideInstruction], context: DecodeContext<'a>) -> Option<Prefix<'a>> {
        (pc < self.0).then(|| Prefix { code: &code[..=pc], context })
    }
}

#[derive(Clone, Copy)]
pub(in crate::staged) struct Prefix<'a> {
    pub(super) code: &'a [WideInstruction],
    context: DecodeContext<'a>,
}

impl Prefix<'_> {
    pub(super) fn prior<'a>(&'a self, rows: &'a [Option<Snapshot>]) -> impl Iterator<Item = (usize, WideInstruction)> + 'a {
        let end = self.code.len() - 1;
        self.code[..end].iter().copied().enumerate().filter(selected(self.context, &rows[..end]))
    }
}

/// Consume only rows on the proven path, never a syntactically skipped arm.
pub(super) fn selected<'a>(context: DecodeContext<'a>, rows: &'a [Option<Snapshot>])
    -> impl FnMut(&(usize, WideInstruction)) -> bool + 'a {
    let mut next = 0;
    move |&(pc, ins)| {
        if pc < next { return false }
        if let Some(test) = Test::decode(context, ins)
            && (pc + 1..=rows.len()).contains(&(ins.jump_target() as usize))
            && rows[pc].as_ref().is_some_and(|row| test.taken(row)) {
            next = ins.jump_target() as usize;
            return false
        }
        true
    }
}
