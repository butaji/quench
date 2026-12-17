use super::*;

#[test]
fn direct_arms_share_the_shape_load_with_the_slot_form() {
    use crate::staged::{Stage, trace::Trace};
    let ops = [IcOp::LoadSlot {
        slot: 0,
        form: Form::Either,
        storage_len: 1,
        rep: Rep::Tagged,
    }];
    let plans = [Arm {
        shapes: &[quench_edge::ShapeId::from_raw(1), quench_edge::ShapeId::from_raw(2)],
        ops: &ops,
        holds: None,
    }];
    let trace = |direct| {
        let mut stage = Trace::default();
        let record = stage.constant(0);
        arms_at(&mut stage, &plans, Reached::bare(record), direct, ()).unwrap();
        stage
    };
    let direct = trace(true);
    let readable = trace(false);
    assert_eq!(direct.holes, readable.holes);
    let loads = |trace: &Trace| {
        trace
            .ops
            .iter()
            .filter(|op| op.contains("load_u32"))
            .count()
    };
    // The layout id and its metadata word no longer need a second lookup.
    assert_eq!(loads(&direct) + 2, loads(&readable));
    // The same form word excludes extras and narrow arena storage in one guard.
    let guards = |trace: &Trace| trace.ops.iter().filter(|op| op.starts_with("guard")).count();
    assert_eq!(guards(&direct) + 1, guards(&readable));
    assert_eq!(guards(&direct), 2, "shape membership and plain storage");
}

#[test]
fn direct_slot_combines_shape_and_storage_without_fixing_the_inline_bit() {
    use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
    use crate::staged::{Stage, trace::Trace};
    let trace = |id| {
        let mut stage = Trace::default();
        let mut at = Reached::bare(stage.constant(0));
        ic::retain_layout(&mut stage, &mut at, true);
        let shape = quench_edge::ShapeId::from_raw(id);
        let (_, layout) = ic::guard_either_layout(&mut stage, &at, shape, 2, ()).unwrap();
        assert!(matches!(layout.slots, crate::staged::object::Slots::Either { .. }));
        assert_eq!(stage.holes, [u64::from(id)]);
        stage.ops
    };
    let ops = trace(5);
    assert_eq!(ops, trace(9));
    assert_eq!(ops.iter().filter(|op| op.starts_with("guard")).count(), 1);
    let mask = format!("{:#x}", !OBJECT.inline_form);
    assert!(ops.iter().any(|op| op.contains(&mask)), "{ops:?}");
}
