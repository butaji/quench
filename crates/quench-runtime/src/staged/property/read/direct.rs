//! Direct reads carried by interpreter records.

use super::{ArenaStage, EntryLookup, FieldPlan, IcOp, Owner, PropertyFrame, ReadPlan};

/// A lane record can carry a direct lookup, never a compiled plan tree.
/// The private field limits construction to the non-recursive cases below.
#[derive(Clone, Copy)]
pub struct DirectRead<'a>(FieldPlan<'a>);

impl<'a> DirectRead<'a> {
    /// Record operations, optionally followed by an entry lookup on a miss.
    #[inline]
    pub fn ops(ops: &'a [IcOp<'a>], entry: Option<EntryLookup>) -> Self {
        Self(match entry {
            Some(entry) if ops.is_empty() => FieldPlan::Entry(entry),
            Some(entry) => FieldPlan::Hinted { ops, entry },
            None => FieldPlan::Ops(ops),
        })
    }

    /// A cached read through the VM.
    #[inline]
    pub fn host(atom: crate::bytecode::Atom, site: u16) -> Self {
        Self(FieldPlan::Host { atom, site })
    }

    /// An intrinsic geometry getter.
    #[inline]
    pub fn geometry(atom: crate::bytecode::Atom) -> Self {
        Self(FieldPlan::Geometry { atom })
    }

    /// A private name guarded by its brand.
    #[inline]
    pub fn private(atom: crate::bytecode::Atom) -> Self {
        Self(FieldPlan::Private { atom })
    }

    /// A length read answered by the frame.
    pub const LENGTH: Self = Self(FieldPlan::Length);
}

impl ReadPlan for DirectRead<'_> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn read<S: ArenaStage, F: PropertyFrame<S>>(
        self,
        stage: &mut S,
        frame: &mut F,
        owner: Owner,
        object: S::Word,
        miss: S::Miss,
    ) -> Option<S::Word> {
        self.0.read_at::<false, _, _>(stage, frame, owner, object, miss)
    }
}
