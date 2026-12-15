//! A named read's plan as a lane record holds it: the constructors of `RecordPlan`.

use super::*;
use quench_edge::LayoutId;

/// The ops of an own-slot plan (`RecordPlan::own`): the layout guard and the slot load.
pub(super) const OWN_PLAN_OPS: usize = 2;

/// A named read's plan as a lane record holds it: the ops the record's own-field hint proves
/// (`staged::ic`), over the object record table the lane bound. The generated row reads it as a
/// specializer reads the plan its site proved (`PlanSource`), so the record's quickened state is
/// data the one staged row runs, not a handler written for it.
#[derive(Clone, Copy)]
pub(crate) struct RecordPlan {
    pub(super) ops: [quench_runtime::staged::ic::IcOp<'static>; 2],
    /// How many of `ops` the plan runs.
    pub(super) len: usize,
    pub(super) records: u64,
    /// The heap whose arrays, functions and ordinary builtins a plan any receiver runs
    /// (`IcOp::Held`) finds the object part of (`Heap::held_other_receiver`); `None` where the
    /// plan runs over direct objects alone.
    pub(super) other: Option<*const Vm>,
    /// Whether the plan starts from the receiver's word rather than its object record
    /// (`IcOp::HeldString`).
    pub(super) word: bool,
    /// The store the record's hint proves (`StorePlan::Layout`), or the add it proves
    /// (`StorePlan::Add`); `None` for a read's plan.
    pub(super) store: Option<quench_runtime::staged::property::StorePlan<'static>>,
    /// Whether the plan's receivers are mostly functions (`own_other`): their object part is
    /// found inline, before any other family.
    pub(super) functions: bool,
    /// A nested read `a.b.c` of two own hops (`FieldPlan::Chain`): each hop's layout, slot and the storage
    /// form its site fixed, the first from the record's hint and the second from its site's entry, and the
    /// base the first reads (`PropertyFrame::nested_base`). `None` for every other plan.
    pub(super) nested: Option<(
        [(quench_runtime::staged::ic::IcOp<'static>, u16, Form); 2],
        quench_runtime::bytecode::FieldBase,
    )>,
    /// A read the frame's host answers (`FieldPlan::Geometry`, `FieldPlan::Length`), which addresses
    /// no record: the receiver's word is its operand. `None` for every other plan.
    pub(super) host: Option<quench_runtime::staged::property::FieldPlan<'static>>,
    /// The VM's entry lookup the plan takes where its ops miss, or alone where `len` is zero
    /// (`FieldPlan::Entry`, `FieldPlan::Hinted`); `None` for every other plan.
    pub(super) entry: Option<quench_runtime::staged::property::EntryKind>,
    /// An own read of the hint's `(layout, slot)` held by value (`FieldPlan::Own`), in place of
    /// `ops`, so the row's plan never lives in a list it addresses; `None` for every other plan.
    pub(super) own: Option<(u32, u16, Option<u32>)>,
}

impl RecordPlan {
    /// The polymorphic read of the record's hint `(layout, slot)`: the own-slot read of the hint, else
    /// the site's inline or hashed entries through the VM (`EntryKind::Polymorphic`).
    #[inline(always)]
    pub(crate) fn polymorphic(layout: LayoutId, slot: u16, records: u64) -> Self {
        Self {
            entry: Some(quench_runtime::staged::property::EntryKind::Polymorphic),
            ..Self::own(layout, slot, records)
        }
    }

    /// A read the VM's entry lookup of `kind` answers alone, over the object records the lane bound.
    #[inline(always)]
    pub(crate) fn entry(kind: quench_runtime::staged::property::EntryKind, records: u64) -> Self {
        let none = quench_runtime::staged::ic::IcOp::GuardLayout(0);
        Self {
            ops: [none, none],
            len: 0,
            records,
            other: None,
            word: false,
            store: None,
            functions: false,
            nested: None,
            host: None,
            entry: Some(kind),
            own: None,
        }
    }

    /// The private name's read of the record (`FieldPlan::Private`), whose atom the lookup names.
    #[inline(always)]
    pub(crate) fn private(atom: u32) -> Self {
        Self::host_read(quench_runtime::staged::property::FieldPlan::Private { atom })
    }
}

impl RecordPlan {
    /// The own-slot read of the hint `(layout, slot)`: one compare of the record's layout id,
    /// whose storage form the site fixed where it fixed one (`own_formed_handler`).
    #[inline(always)]
    pub(crate) fn own_word(layout: LayoutId, slot: u16, form: Option<u32>, records: u64) -> Self {
        let none = quench_runtime::staged::ic::IcOp::GuardLayout(layout);
        Self {
            ops: [none, none],
            len: 0,
            records,
            other: None,
            word: false,
            store: None,
            functions: false,
            nested: None,
            host: None,
            entry: None,
            own: Some((layout, slot, form)),
        }
    }

    /// `own_word` as ops, which a receiver of any object part (`own_other`) or a polymorphic
    /// read (`polymorphic`) extends.
    #[inline(always)]
    pub(crate) fn own(layout: LayoutId, slot: u16, records: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let load = IcOp::LoadSlot {
            slot,
            form: quench_runtime::staged::ic::form_of_layout(layout),
            storage_len: usize::from(slot) + 1,
            rep: quench_runtime::typed_ir::Representation::Tagged,
        };
        Self {
            ops: [IcOp::GuardLayout(layout), load],
            len: OWN_PLAN_OPS,
            records,
            other: None,
            word: false,
            store: None,
            functions: false,
            nested: None,
            host: None,
            entry: None,
            own: None,
        }
    }

    /// `own` of a receiver of any object part (`Heap::held_other_receiver`): a function's record
    /// takes the same layout compare.
    #[inline(always)]
    pub(crate) fn own_other(layout: LayoutId, slot: u16, records: u64, heap: *const Vm) -> Self {
        Self {
            other: Some(heap),
            functions: true,
            ..Self::own(layout, slot, records)
        }
    }

    /// The read of one object's own constant (`IcOp::OwnConstant`) from the receiver's word,
    /// which equals the object's own word (`Vm::own_constant_word_operands`): one compare of the
    /// register, no record addressed.
    #[inline(always)]
    pub(crate) fn own_constant(object: u64, watch: u64, value: u64) -> Self {
        let read = quench_runtime::staged::ic::IcOp::OwnConstant {
            record: object,
            watch,
            value,
        };
        Self {
            ops: [read, read],
            len: 1,
            records: 0,
            other: None,
            word: true,
            store: None,
            functions: false,
            nested: None,
            host: None,
            entry: None,
            own: None,
        }
    }

    /// The `length` of the receiver's word read by `length` (`IcOp::ArrayLength` or
    /// `IcOp::StringLength`), no record addressed before it.
    #[inline(always)]
    pub(crate) fn length(length: quench_runtime::staged::ic::IcOp<'static>) -> Self {
        Self {
            ops: [length, length],
            len: 1,
            records: 0,
            other: None,
            word: true,
            store: None,
            functions: false,
            nested: None,
            host: None,
            entry: None,
            own: None,
        }
    }

    /// `own_other` of a layout whose storage form `form` the row's site fixed.
    #[inline(always)]
    pub(crate) fn own_other_formed(
        layout: LayoutId,
        form: u32,
        slot: u16,
        records: u64,
        heap: *const Vm,
    ) -> Self {
        let mut plan = Self::own_other(layout, slot, records, heap);
        plan.ops[0] = quench_runtime::staged::ic::IcOp::GuardFormed { id: layout, form };
        plan
    }

    /// The read through a prototype hint whose operands are `guard`, `watch` and `value`
    /// (`IcOp::Held`).
    #[inline(always)]
    pub(crate) fn held(
        guard: u64,
        watch: u64,
        value: u64,
        records: u64,
        other: Option<*const Vm>,
    ) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let held = IcOp::Held {
            guard,
            watch,
            value,
        };
        Self {
            ops: [held, held],
            len: 1,
            records,
            other,
            word: false,
            store: None,
            functions: false,
            nested: None,
            host: None,
            entry: None,
            own: None,
        }
    }
}

impl RecordPlan {
    /// The own-field store of the hint `(layout, slot)`: one compare of the record's layout id,
    /// whose entry names the storage form (`StorePlan::Layout`); what it refuses is the VM's.
    #[inline(always)]
    pub(crate) fn own_store(layout: LayoutId, slot: u16, records: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        use quench_runtime::staged::property::{StoreJoin, StorePlan};
        let none = IcOp::GuardLayout(layout);
        let store = StorePlan::Layout {
            id: layout,
            slot,
            join: StoreJoin::Host,
        };
        Self {
            ops: [none, none],
            len: 0,
            records,
            other: None,
            word: false,
            store: Some(store),
            functions: false,
            nested: None,
            host: None,
            entry: None,
            own: None,
        }
    }

    /// The store the hint `(layout, slot)` proves for a tracked (`narrow` false) or narrow store
    /// (`StorePlan::Hinted`), a refusal leaving to the VM's own-field store.
    #[inline(always)]
    pub(crate) fn own_hinted(layout: LayoutId, slot: u16, records: u64, narrow: bool) -> Self {
        use quench_runtime::staged::property::{StoreJoin, StorePlan};
        let store = StorePlan::Hinted {
            id: layout,
            slot,
            narrow,
            join: StoreJoin::Host,
        };
        Self {
            store: Some(store),
            ..Self::own_store(layout, slot, records)
        }
    }

    /// The store into the own fields of an array whose layout id is `layout` (`StorePlan::Cell`): the
    /// receiver's object part reached through the VM (`other`), as the cell read reaches it.
    #[inline(always)]
    pub(crate) fn cell_store(layout: LayoutId, slot: u16, records: u64, heap: *const Vm) -> Self {
        let store = quench_runtime::staged::property::StorePlan::Cell { id: layout, slot };
        Self {
            store: Some(store),
            other: Some(heap),
            ..Self::own_store(layout, slot, records)
        }
    }

    /// The store the hint `(layout, slot)` and the site's polymorphic entries prove
    /// (`StorePlan::Polymorphic`).
    #[inline(always)]
    pub(crate) fn own_polymorphic(layout: LayoutId, slot: u16, records: u64) -> Self {
        let store = quench_runtime::staged::property::StorePlan::Polymorphic { id: layout, slot };
        Self {
            store: Some(store),
            ..Self::own_store(layout, slot, records)
        }
    }

    /// The general cached write of a public name (`StorePlan::Host`): the VM's cached store or
    /// add, which a refusal leaves to the lane's general store.
    #[inline(always)]
    pub(crate) fn general_store(records: u64) -> Self {
        Self {
            store: Some(quench_runtime::staged::property::StorePlan::Host),
            ..Self::own_store(0, 0, records)
        }
    }

    /// The adding store of a named store record whose site may add its property (`StorePlan::Add`):
    /// the VM's proved or cached add completes it (`PropertyFrame::field_add`).
    #[inline(always)]
    pub(crate) fn own_add() -> Self {
        Self {
            store: Some(quench_runtime::staged::property::StorePlan::Add),
            ..Self::own_store(0, 0, 0)
        }
    }

    /// The read of a string receiver through a `String.prototype` hint whose operands are
    /// `watch` and `value` (`IcOp::HeldString`), from the receiver's word.
    #[inline(always)]
    pub(crate) fn held_string(watch: u64, value: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let held = IcOp::HeldString { watch, value };
        Self {
            ops: [held, held],
            len: 1,
            records: 0,
            other: None,
            word: true,
            store: None,
            functions: false,
            nested: None,
            host: None,
            entry: None,
            own: None,
        }
    }

    /// The read of a number receiver through a `Number.prototype` hint whose operands are `watch`
    /// and `value` (`IcOp::HeldNumber`), from the receiver's word.
    #[inline(always)]
    pub(crate) fn held_number(watch: u64, value: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let held = IcOp::HeldNumber { watch, value };
        Self {
            ops: [held, held],
            len: 1,
            records: 0,
            other: None,
            word: true,
            store: None,
            functions: false,
            nested: None,
            host: None,
            entry: None,
            own: None,
        }
    }

    /// The own field a getter's hint returns (`IcOp::GetterOwn`), over the object records the lane
    /// bound: the receiver's layout `guard`, the watch on its prototype and the slot `slot`.
    #[inline(always)]
    pub(crate) fn getter(guard: u64, watch: u64, slot: u16, records: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let read = IcOp::GetterOwn { guard, watch, slot };
        Self {
            ops: [read, read],
            len: 1,
            records,
            other: None,
            word: false,
            store: None,
            functions: false,
            nested: None,
            host: None,
            entry: None,
            own: None,
        }
    }
}
