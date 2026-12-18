use std::ops::Range;

use iced_x86::Instruction;

use super::{Flow, Reloc};

/// Original fields are spans in `Projection`; folded branches own one new field.
pub(super) enum Fields {
    Original(Range<usize>),
    Folded(Reloc),
}

impl Fields {
    pub(super) fn slice<'a>(&'a self, source: &'a [Reloc]) -> &'a [Reloc] {
        match self {
            Self::Original(span) => &source[span.clone()],
            Self::Folded(field) => std::slice::from_ref(field),
        }
    }
}

/// Sorted relocation fields and the operations indexed against that source.
pub(super) struct Projection<'fields, 'ops> {
    pub(super) fields: std::borrow::Cow<'fields, [Reloc]>,
    pub(super) ops: &'ops mut Vec<Op>,
}

impl Projection<'_, '_> {
    pub(super) fn relocs<'a>(&'a self, op: &'a Op) -> &'a [Reloc] {
        op.fields.slice(self.fields.as_ref())
    }
}

pub(super) struct Op {
    pub(super) fields: Fields,
    pub(super) instr: Instruction,
    pub(super) flow: Flow,
}

impl Op {
    pub(super) fn target(&self) -> Option<u64> {
        match self.flow {
            Flow::Jump(target) | Flow::Branch(target) => target,
            Flow::Plain => None,
        }
    }
}
