//! The plans a lane frame reads back: `RecordPlan`'s nested and host reads and `LanePlans`'s `PlanSource`.

use quench_rows::ShapeId;
use quench_edge::LayoutId;
use super::*;

impl RecordPlan {
    /// The nested read `a.b.c` of two own hops: `first` the record's hint (the layout and slot
    /// of the first object), `second` the site's entry for the intermediate object, each with the
    /// storage form its site fixed, and `base` the base the first hop reads. One shape compare and
    /// one slot load per hop.
    #[inline(always)]
    pub(crate) fn nested(
        first: (u32, u16, Form),
        second: (u32, u16, Form),
        base: quench_runtime::bytecode::FieldBase,
    ) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let none = IcOp::GuardLayout(LayoutId::from_raw(first.0));
        let hops = [
            (IcOp::GuardShape(ShapeId::from_raw(first.0)), first.1, first.2),
            (IcOp::GuardShape(ShapeId::from_raw(second.0)), second.1, second.2),
        ];
        Self {
            ops: [none, none],
            len: 0,
            other: None,
            word: false,
            store: None,
            functions: false,
            nested: Some((hops, base)),
            host: None,
            entry: None,
            own: None,
        }
    }

    /// `nested` whose second hop is the intermediate object's layout id `layout` in the fixed `form`
    /// (`IcOp::GuardFormed`): one compare of the record's own word proves its shape and form, so the hop
    /// reads its slot untested (`requicken_nested` stamped the id).
    #[inline(always)]
    pub(crate) fn nested_formed(
        first: (u32, u16, Form),
        (layout, slot, form): (u32, u16, Form),
        base: quench_runtime::bytecode::FieldBase,
    ) -> Self {
        use quench_runtime::{staged::ic::IcOp, value_vec::INLINE_FORM};
        let none = IcOp::GuardLayout(LayoutId::from_raw(first.0));
        let bits = matches!(form, Form::Packed)
            .then_some(INLINE_FORM)
            .unwrap_or_default();
        let hops = [
            (IcOp::GuardShape(ShapeId::from_raw(first.0)), first.1, first.2),
            (
                IcOp::GuardFormed {
                    id: LayoutId::from_raw(layout),
                    form: bits,
                },
                slot,
                form,
            ),
        ];
        Self {
            ops: [none, none],
            len: 0,
            other: None,
            word: false,
            store: None,
            functions: false,
            nested: Some((hops, base)),
            host: None,
            entry: None,
            own: None,
        }
    }

    /// A read the frame's host answers (`plan`, a `FieldPlan::Geometry` or `FieldPlan::Length`):
    /// no record is addressed, so the plan's operands are the receiver's word alone.
    #[inline(always)]
    pub(crate) fn host_read(plan: quench_runtime::staged::property::FieldPlan<'static>) -> Self {
        let none = quench_runtime::staged::ic::IcOp::GuardShape(ShapeId::from_raw(0));
        Self {
            ops: [none, none],
            len: 0,
            other: None,
            word: false,
            store: None,
            functions: false,
            nested: None,
            host: Some(plan),
            entry: None,
            own: None,
        }
    }
}

/// The plans a lane frame holds: the record's own read, its store, its nested chain, or its host read, or none.
#[derive(Clone, Copy)]
pub(crate) struct LanePlans {
    pub(super) read: Option<([quench_runtime::staged::ic::IcOp<'static>; 2], usize)>,
    pub(super) store: Option<quench_runtime::staged::property::StorePlan<'static>>,
    pub(super) nested: Option<[(quench_runtime::staged::ic::IcOp<'static>, u16, Form); 2]>,
    pub(super) host: Option<quench_runtime::staged::property::FieldPlan<'static>>,
    pub(super) entry: Option<quench_runtime::staged::property::EntryLookup>,
    pub(super) own: Option<(LayoutId, u16, Option<u32>)>,
}

impl quench_runtime::staged::property::PlanSource for LanePlans {
    type Read<'a> = quench_runtime::staged::property::FieldPlan<'a>;

    #[inline(always)]
    fn field_plan(
        &self,
        _lookup: quench_runtime::bytecode::FieldLookup,
    ) -> Option<quench_runtime::staged::property::FieldPlan<'_>> {
        if let Some(host) = self.host {
            return Some(host);
        }
        use quench_runtime::staged::property::FieldPlan;
        if let Some((layout, slot, form)) = self.own {
            return Some(FieldPlan::Own { layout, slot, form });
        }
        match (self.read.as_ref(), self.entry) {
            (Some((ops, len)), Some(entry)) if *len > 0 => Some(FieldPlan::Hinted {
                ops: &ops[..*len],
                entry,
            }),
            (_, Some(entry)) => Some(FieldPlan::Entry(entry)),
            (read, None) => read.map(|(ops, len)| FieldPlan::Ops(&ops[..*len])),
        }
    }
    /// A nested read's two own hops, as the record holds them.
    #[inline]
    fn nested_hops(&self) -> Option<[(quench_runtime::staged::ic::IcOp<'static>, u16, Form); 2]> {
        self.nested
    }
    #[inline]
    fn store_plan(&self, _site: u16) -> Option<quench_runtime::staged::property::StorePlan<'_>> {
        // The VM's own-field hit completes what the layout store refuses (`StoreJoin::Host`), and
        // the VM's adds complete an add record's store (`StorePlan::Add`).
        self.store
    }
}
