use quench_edge::ShapeId;

use super::*;
use crate::Value;
use crate::heap::{Heap, Object};
use crate::staged::{Concrete, Stage};

/// The interpreter's reading of `run`: `None` for a miss.
fn concrete(heap: &Heap, ops: &[IcOp], object: Value) -> Option<Value> {
    let mut stage = Concrete::reading(heap);
    let record = heap.object(object)? as *const Object as u64;
    run(&mut stage, ops, Reached::bare(record), ()).map(Value::from_bits)
}

/// A prototype's read guards the receiver's and the prototype's shapes; a receiver of
/// another shape, a prototype of another, or a record with no object prototype misses.
#[test]
fn an_op_list_reads_a_prototype_slot_and_misses_past_its_guards() {
    let mut heap = Heap::new();
    for shape in 1..=2_u32 {
        heap.register_property_shape(shape, shape.index(), None);
    }
    let prototype = heap.alloc_object(Object::new(Value::NULL));
    heap.property_add(prototype, Value::number(1.5), 1);
    heap.mark_prototype(prototype);
    let object = heap.alloc_object(Object::new(prototype));
    heap.property_add(object, Value::number(7.0), 1);
    heap.property_add(object, Value::number(8.0), 2);
    let (own, holder) = (
        heap.object(object).unwrap().exact_shape(),
        heap.object(prototype).unwrap().exact_shape(),
    );
    let read = read_prototype_slot;
    assert_eq!(
        concrete(&heap, &read(own, holder), object),
        Some(Value::number(1.5))
    );
    let load = own_slot_load();
    assert_eq!(
        concrete(&heap, &[IcOp::GuardShape(own), load], object),
        Some(Value::number(8.0))
    );
    assert_eq!(
        concrete(&heap, &[IcOp::GuardShape(holder), load], object),
        None
    );
    assert_eq!(concrete(&heap, &read(holder, holder), object), None);
    assert_eq!(concrete(&heap, &read(own, own), object), None);
    assert_eq!(concrete(&heap, &read(holder, holder), prototype), None);
}

fn own_slot_load() -> IcOp<'static> {
    IcOp::LoadSlot {
        slot: 1,
        form: Form::Either,
        storage_len: 2,
        rep: Rep::Tagged,
    }
}

/// A prototype-selected constant answers for the link of the receiver's prototype and
/// misses for any other.
#[test]
fn a_prototype_constant_is_selected_by_the_receivers_link() {
    let mut heap = Heap::new();
    let prototype = heap.alloc_object(Object::new(Value::NULL));
    heap.mark_prototype(prototype);
    let object = heap.alloc_object(Object::new(prototype));
    let (link, shape) = {
        let record = heap.object(object).unwrap();
        (record.proto_link().bits(), record.exact_shape())
    };
    let (one, two) = (Value::number(1.5).to_bits(), Value::number(2.5).to_bits());
    assert_eq!(
        concrete(
            &heap,
            &[
                IcOp::GuardShape(shape),
                IcOp::PrototypeConstants(&[(link ^ 1, one), (link, two)])
            ],
            object
        ),
        Some(Value::number(2.5))
    );
    assert_eq!(
        concrete(
            &heap,
            &[
                IcOp::GuardShape(shape),
                IcOp::PrototypeConstants(&[(link ^ 1, one)])
            ],
            object
        ),
        None
    );
}

/// The interpreter keeps its typed prototype read (`Heap::holder_property_get_flat`),
/// which routing through `run` made slower (deltablue +1.6%); it reads what the staged
/// `LoadPrototypeSlot` reads at every slot of a prototype, of narrow and wide layouts.
#[test]
fn the_interpreters_prototype_read_agrees_with_the_staged_one() {
    let mut heap = Heap::new();
    let wide = crate::value_vec::INLINE_PROPERTY_COUNT + 2;
    for shape in 1..=wide as u32 {
        heap.register_property_shape(shape, shape.index(), None);
    }
    for len in [1, wide] {
        let prototype = heap.alloc_object(Object::new(Value::NULL));
        for slot in 0..len {
            heap.property_add(prototype, Value::number(slot as f64 + 0.5), slot as u32 + 1);
        }
        heap.mark_prototype(prototype);
        let object = heap.alloc_object(Object::new(prototype));
        let holder = heap.object(prototype).unwrap();
        for slot in 0..len {
            // SAFETY: the prototype's exact shape holds `slot` outside dictionary storage.
            let interpreter = unsafe { heap.holder_property_get_flat(holder, slot) };
            assert_eq!(
                concrete(
                    &heap,
                    &[
                        IcOp::Prototype,
                        IcOp::GuardShape(holder.exact_shape()),
                        IcOp::LoadPrototypeSlot(slot as u16)
                    ],
                    object
                ),
                Some(interpreter),
                "slot {slot} of {len}"
            );
        }
    }
}

/// A row calls `site` in an order its operand values never change: the same ops over two
/// sites give one trace and differ only in what the holes took.
#[test]
fn site_values_change_holes_not_the_trace() {
    let read = |shape: ShapeId, slot: u16| {
        let mut trace = super::super::trace::Trace::default();
        let at = Reached::bare(0);
        let record = trace.constant(0);
        let at = Reached { record, ..at };
        let ops = [
            IcOp::GuardShape(shape),
            IcOp::LoadSlot {
                slot,
                form: Form::Either,
                storage_len: usize::from(slot) + 1,
                rep: Rep::Tagged,
            },
        ];
        run(&mut trace, &ops, at, ()).expect("a load ends the read");
        let mut known = super::super::trace::Trace::default();
        let record = known.constant(0);
        own_field(&mut known, record, shape, slot, ()).expect("direct receiver");
        assert_eq!(known.holes, trace.holes);
        trace
    };
    let (first, second) = (read(ShapeId::from_raw(5), 1), read(ShapeId::from_raw(6), 0));
    assert_eq!(
        first.ops, second.ops,
        "the trace never depends on a site value"
    );
    // Both physical displacements come from the same logical slot.
    assert_eq!(first.holes, [5, 8, 4]);
    let last = read(ShapeId::from_raw(5), u16::MAX);
    assert_eq!(last.ops, first.ops);
    assert_eq!(last.holes, [5, 8 * u64::from(u16::MAX), 4 * u64::from(u16::MAX)]);
    assert_eq!(second.holes, [6, 0, 0]);
}

fn read_prototype_slot(receiver: ShapeId, holder: ShapeId) -> [IcOp<'static>; 4] {
    [
        IcOp::GuardShape(receiver),
        IcOp::Prototype,
        IcOp::GuardShape(holder),
        IcOp::LoadPrototypeSlot(0),
    ]
}

#[test]
fn a_guard_reuses_the_auxiliary_word_across_composed_reads() {
    let mut trace = super::super::trace::Trace::default();
    let record = trace.constant(0);
    let auxiliary = super::super::object::aux_word(&mut trace, record);
    let loads = |trace: &super::super::trace::Trace| {
        trace
            .ops
            .iter()
            .filter(|op| op.contains("load_u32"))
            .count()
    };
    let before = loads(&trace);
    assert!(before > 0);
    let at = Reached {
        auxiliary: Some(auxiliary),
        ..Reached::bare(record)
    };
    let shape = ShapeId::from_raw(5);
    guard_shape(&mut trace, &at, shape, ()).unwrap();
    guard_shape_formed(&mut trace, &at, shape, ()).unwrap();
    assert_eq!(loads(&trace), before);
    assert_eq!(trace.holes, [5, 5]);
}

/// Reaching another record ends the previous proof even when the next
/// guard asks for exactly the same shape.
#[test]
fn layout_evidence_is_local_to_the_reached_receiver() {
    let mut trace = super::super::trace::Trace::default();
    let mut at = Reached::bare(trace.constant(0));
    let guard = IcOp::GuardShape(ShapeId::from_raw(5));
    retain_layout(&mut trace, &mut at, true);
    let first = at.auxiliary.unwrap();
    assert!(run_op(&mut trace, &guard, &mut at, ()).is_continue());
    assert!(at.slot_receiver().is_some());

    assert!(run_op(&mut trace, &IcOp::Prototype, &mut at, ()).is_continue());
    assert!(at.auxiliary.is_none());
    assert!(at.slot_receiver().is_none());
    retain_layout(&mut trace, &mut at, true);
    assert_ne!(at.auxiliary.unwrap(), first);
    assert!(run_op(&mut trace, &guard, &mut at, ()).is_continue());
    assert!(at.slot_receiver().is_some());
}

#[test]
fn a_slot_requires_the_current_records_proof() {
    let mut heap = Heap::new();
    for shape in 1..=3_u32 {
        heap.register_property_shape(shape, shape as usize, None);
    }
    let prototype = heap.alloc_object(Object::new(Value::NULL));
    heap.mark_prototype(prototype);
    let object = heap.alloc_object(Object::new(prototype));
    heap.property_add(object, Value::integer(1), 1);
    heap.property_add(object, Value::integer(2), 2);
    let guard = IcOp::GuardShape(heap.object(object).unwrap().exact_shape());
    let load = own_slot_load();
    assert_eq!(concrete(&heap, &[load], object), None);
    assert_eq!(
        concrete(&heap, &[guard, load], object),
        Some(Value::integer(2))
    );
    assert_eq!(
        concrete(&heap, &[guard, IcOp::Prototype, load], object),
        None
    );
    heap.property_add(object, Value::integer(3), 3);
    assert_eq!(concrete(&heap, &[guard, load], object), None);
    let fresh = IcOp::GuardShape(heap.object(object).unwrap().exact_shape());
    assert_eq!(
        concrete(&heap, &[fresh, load], object),
        Some(Value::integer(2))
    );
}

#[test]
fn a_held_read_composes_with_a_preloaded_layout_without_reloading_it() {
    for op in [
        IcOp::Held {
            guard: 17,
            value: 8,
        },
        IcOp::GetterOwn { guard: 17, slot: 1 },
    ] {
        let trace = |preload: bool| {
            let mut stage = super::super::trace::Trace::default();
            let record = stage.constant(0);
            let word = preload.then(|| layout_id(&mut stage, record));
            let at = Reached {
                word,
                ..Reached::bare(record)
            };
            run(&mut stage, &[op], at, ()).unwrap();
            stage
        };
        let direct = trace(false);
        let composed = trace(true);
        assert_eq!(direct.ops, composed.ops);
        assert_eq!(direct.holes, composed.holes);
    }
}

#[test]
fn a_layout_read_provisions_only_its_proven_displacement() {
    use crate::staged::property::OwnRead;
    for (bits, expected) in [(0, 8), (OBJECT.inline_form, 4)] {
        let id = crate::heap::layouts::intern(u64::from(bits));
        let form = form_of_layout(id);
        let plan = OwnRead::for_form(id, 1, form);
        assert_eq!(plan.form, Some(bits));
        let mut trace = super::super::trace::Trace::default();
        let record = trace.constant(0);
        let ops = [
            IcOp::GuardFormed { id, form: bits },
            IcOp::LoadSlot {
                slot: plan.slot,
                form,
                storage_len: 2,
                rep: Rep::Tagged,
            },
        ];
        run(&mut trace, &ops, Reached::bare(record), ()).unwrap();
        assert_eq!(trace.holes, [u64::from(id.raw()), expected]);
    }
}

#[test]
fn direct_receiver_decodes_only_the_canonical_record_range() {
    use crate::staged::object::ObjectRecords;
    let capacity = crate::heap::NATIVE_OBJECT_LAYOUT.record_capacity as u64;
    let first = Value::direct_object(0).to_bits();
    let mut stage = Concrete::over(Default::default());
    let mut decode = |word| ObjectRecords::direct_id(&mut stage, word, ()).map(|id| id.index());
    for index in [0, 1, capacity / 2, capacity - 1] {
        let word = Value::direct_object(index as u32).to_bits();
        assert_eq!(decode(word), Some(index));
    }
    for word in [first - 1, first + capacity, Value::NULL.to_bits(), u64::MAX] {
        assert_eq!(decode(word), None);
    }
    // The general edge ignores unused middle bits. A fast miss must leave
    // their interpretation to that edge instead of including them in the id.
    let padded = first | (1 << 32) | 7;
    assert_eq!(Value::from_bits(padded).direct_object_index(), Some(7));
    assert_eq!(decode(padded), None);
}
