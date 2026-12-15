//! The property rows on the concrete stage, against the heap's own object model.

use crate::bytecode::Atom;
use quench_rows::ShapeId;

use super::ic::IcOp;
use super::property::{Arm, FieldPlan, Owner, StoreArm, StoreJoin, StorePlan, read_with};
use super::test_frame::{Hooks, SitePlans, TestFrame};
use super::test_words::ANSWER;
use super::*;
use crate::bytecode::{FieldBase, Operand};
use crate::heap::{Heap, Object};
use crate::typed_ir::Type;
use crate::{Value, ValueType};
mod host_plans;
mod own_reads;
mod stores;

/// A frame over `registers` whose property callouts are on (logged, answering as `answers` says),
/// over the object records `records` and the site's `plans`; `this` is register 0.
fn host_frame<'p>(records: u64, plans: &'p SitePlans, registers: Vec<u64>) -> TestFrame<'p> {
    let this = registers[0];
    TestFrame::with(
        registers,
        Hooks {
            host: true,
            object_records: Some(records),
            this: Some(this),
            ..Default::default()
        },
    )
    .with_plans(Some(plans))
}

/// The leaked op list of a plan, which a test holds for its whole run.
fn ops(list: Vec<IcOp<'static>>) -> &'static [IcOp<'static>] {
    Box::leak(list.into_boxed_slice())
}

/// An own read of `slot` of an object of `shape` that keeps `len` values.
fn own(shape: ShapeId, slot: u16, len: usize) -> FieldPlan<'static> {
    FieldPlan::Ops(ops(vec![
        IcOp::GuardShape(shape),
        IcOp::LoadSlot {
            slot,
            form: Form::Either,
            storage_len: len,
            rep: crate::typed_ir::Representation::Tagged,
        },
    ]))
}

const NO_STORE: StorePlan<'static> = StorePlan::Host;

/// A heap whose shapes `1..=count` extend one another.
fn heap_of(count: u32) -> Heap {
    let mut heap = Heap::new();
    for shape in 1..=count {
        heap.register_property_shape(shape, shape.index(), None);
    }
    heap
}

/// An object holding `values` in slots `0..`, and its exact shape.
fn object_of(heap: &mut Heap, values: &[Value]) -> (Value, ShapeId) {
    let object = heap.alloc_object(Object::new(Value::NULL));
    for (index, value) in values.iter().enumerate() {
        heap.property_add(object, *value, index as u32 + 1);
    }
    let shape = heap.object(object).unwrap().exact_shape();
    (object, shape)
}

/// `plan` read from `object` on the concrete stage, by a frame that holds no proof.
fn read(heap: &Heap, plan: FieldPlan<'static>, object: Value) -> Option<Value> {
    let plans = SitePlans {
        read: plan,
        store: NO_STORE,
    };
    let mut frame = host_frame(records(heap), &plans, vec![0]);
    let mut stage = Concrete::new(heap.property_values_base());
    read_with(
        &mut stage,
        &mut frame,
        (Owner::Temporary, false),
        object.to_bits(),
        plan,
        (),
    )
    .map(Value::from_bits)
}

/// The step of `operation` on a host frame, with its log.
fn run(answers: bool, operation: Operation<u64, ()>) -> (Option<u64>, Vec<&'static str>) {
    let plans = SitePlans {
        read: FieldPlan::Host { atom: 1, site: 2 },
        store: StorePlan::Add,
    };
    let mut frame = host_frame(0, &plans, vec![Value::integer(1).to_bits(); 4]);
    frame.hooks.answers = answers;
    let mut stage = Concrete::new(std::ptr::null());
    let word = match step(&mut stage, &mut frame, operation) {
        Step::Value(word) => Some(word),
        Step::Unresolved => None,
        Step::Control(_) => panic!("a property operation transfers no control"),
    };
    (word, std::mem::take(&mut frame.log))
}

/// `plan` read from `object` as register 1's owner, by a frame claiming `proven`; the word read
/// and the shapes its guards recorded.
fn read_owned_by(
    heap: &Heap,
    plan: FieldPlan<'static>,
    object: Value,
    proven: Option<u32>,
) -> (Option<Value>, Vec<u32>) {
    let plans = SitePlans {
        read: plan,
        store: NO_STORE,
    };
    let mut frame = host_frame(records(heap), &plans, vec![0]);
    frame.hooks.proven = proven;
    let mut stage = Concrete::new(heap.property_values_base());
    let lookup = FieldLookup::Atom {
        atom: Atom::from_raw(0),
        base: FieldBase::register(1),
        cache_site: 0,
    };
    frame.registers = vec![0, object.to_bits()];
    let word = match property::property_step_of::<{ op_kind::GET_FIELD }, _, _>(
        &mut stage,
        &mut frame,
        Operation::GetField {
            base: FieldBase::register(1),
            lookup,
            destination: 0,
        },
    ) {
        Step::Value(word) => Some(Value::from_bits(word)),
        _ => None,
    };
    (word, std::mem::take(&mut frame.proved))
}

/// `operation` run over `registers` under `plan`, by a frame that holds no proof: the word the
/// row stored (none where it left) and the callouts it made.
#[inline(never)]
fn store_step<const KIND: u16>(
    heap: &mut Heap,
    plan: StorePlan<'static>,
    registers: Vec<u64>,
    operation: Operation<u64, ()>,
) -> (Option<Value>, Vec<&'static str>) {
    let plans = SitePlans {
        read: FieldPlan::Host { atom: 0, site: 0 },
        store: plan,
    };
    let mut frame = host_frame(records(heap), &plans, registers);
    let mut stage = Concrete::storing(&*heap);
    let word = match property::property_step_of::<KIND, _, _>(&mut stage, &mut frame, operation) {
        Step::Value(word) => Some(Value::from_bits(word)),
        _ => None,
    };
    (word, std::mem::take(&mut frame.log))
}

/// `plan` run as the store of `value` to `object`'s field.
fn store(
    heap: &mut Heap,
    plan: StorePlan<'static>,
    object: Value,
    value: Value,
) -> (Option<Value>, Vec<&'static str>) {
    let operation = Operation::SetField {
        value: 2,
        base: Some(1),
        atom: Atom::from_raw(7),
        site: 3,
        strict: false,
    };
    store_step::<{ op_kind::SET_FIELD }>(
        heap,
        plan,
        vec![0, object.to_bits(), value.to_bits()],
        operation,
    )
}
