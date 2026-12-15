//! The property rows on the concrete stage, against the heap's own object model.

use crate::staged::tests::ArenaInterpreter as Concrete;
use super::ic::IcOp;
use super::property::{
    Arm, FieldPlan, Owner, PlanSource, StoreArm, StoreJoin, StorePlan, read_with,
};
use super::test_words::ANSWER;
use super::*;
use crate::bytecode::{FieldBase, Operand};
use crate::heap::{Heap, Object};
use crate::typed_ir::Type;
use crate::{Value, ValueType};
mod host_plans;
mod own_reads;
mod stores;

/// The plans of a test site: `lookup`'s read, cache site `store`'s store.
struct Plans {
    read: FieldPlan<'static>,
    store: StorePlan<'static>,
}

impl PlanSource for Plans {
    type Read<'a> = FieldPlan<'a>;

    fn field_plan(&self, _lookup: FieldLookup) -> Option<FieldPlan<'_>> {
        Some(self.read)
    }
    fn store_plan(&self, _site: u16) -> Option<StorePlan<'_>> {
        Some(self.store)
    }
}

/// A frame over a few registers and the heap's object records, whose callouts log their name.
struct Host<'p> {
    registers: Vec<u64>,
    records: u64,
    plans: &'p Plans,
    plan_reads: std::cell::Cell<usize>,
    answers: bool,
    log: Vec<&'static str>,
    /// The shape this frame claims it proved of every owner, and the shapes its guards recorded.
    proven: Option<u32>,
    proved: Vec<u32>,
}

impl<'p> Host<'p> {
    fn new(records: u64, plans: &'p Plans, registers: Vec<u64>) -> Self {
        Self {
            registers,
            records,
            plans,
            plan_reads: std::cell::Cell::new(0),
            answers: true,
            log: Vec::new(),
            proven: None,
            proved: Vec::new(),
        }
    }

    fn call(&mut self, name: &'static str) -> bool {
        self.log.push(name);
        self.answers
    }
}

impl Frame<Concrete> for Host<'_> {
    type Fact = ();
    type Control = Edge;
    fn fact(&self, _register: Register) {}
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        self.registers[usize::from(register)]
    }
    fn write(&mut self, _stage: &mut Concrete, register: Register, value: u64, _fact: ()) {
        self.registers[usize::from(register)] = value;
    }
    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        self.registers[0]
    }
    fn define_this(&mut self, _stage: &mut Concrete, destination: Register, this: u64) {
        self.registers[usize::from(destination)] = this;
    }
    fn constant(&mut self, _stage: &mut Concrete, constant: Constant) -> (u64, ()) {
        (constant.value.to_bits(), ())
    }
    fn truthiness(&mut self, _stage: &mut Concrete, _register: Register) -> Option<bool> {
        None
    }
    fn branch(&mut self, _stage: &mut Concrete, condition: bool) -> Edge {
        if condition {
            Edge::Target
        } else {
            Edge::Following
        }
    }
    fn jump(&mut self, _stage: &mut Concrete) -> Edge {
        Edge::Target
    }
    fn boolean(&mut self, _stage: &mut Concrete, condition: bool) -> (u64, ()) {
        (Value::boolean(condition).to_bits(), ())
    }

    fn object_records(&mut self, _stage: &mut Concrete) -> Option<u64> {
        Some(self.records)
    }
}

impl GlobalFrame<Concrete> for Host<'_> {}

impl EnvironmentFrame<Concrete> for Host<'_> {}
impl crate::staged::HostStepFrame<Concrete> for Host<'_> {}

impl crate::staged::CallFrame<Concrete> for Host<'_> {}

impl<'p> PropertyFrame<Concrete> for Host<'p> {
    type Plans = &'p Plans;
    fn plans(&self) -> &'p Plans {
        self.plan_reads.set(self.plan_reads.get() + 1);
        self.plans
    }

    fn proven_shape(
        &mut self,
        _stage: &mut Concrete,
        _owner: Owner,
    ) -> Option<(u32, crate::staged::ShapeFact)> {
        self.proven
            .map(|shape| (shape, crate::staged::ShapeFact::entry_guard()))
    }
    fn prove_shape(
        &mut self,
        _stage: &mut Concrete,
        _owner: Owner,
        (shape, _): (u32, crate::staged::Shaped<u64>),
        _direct: bool,
    ) {
        self.proved.push(shape);
    }
    fn field_get_host(
        &mut self,
        _stage: &mut Concrete,
        _object: u64,
        _atom: u32,
        _site: u16,
        _miss: (),
    ) -> Option<u64> {
        self.call("field_get_host").then_some(ANSWER)
    }
    fn field_add(
        &mut self,
        _stage: &mut Concrete,
        _object: u64,
        _atom: u32,
        _site: u16,
        _value: u64,
        _miss: (),
    ) -> Option<()> {
        self.call("field_add").then_some(())
    }
    fn field_store_host(
        &mut self,
        _stage: &mut Concrete,
        _object: u64,
        _atom: u32,
        _site: u16,
        _value: u64,
        _miss: (),
    ) -> Option<()> {
        self.call("field_store_host").then_some(())
    }
    fn field_store_bound(
        &mut self,
        _stage: &mut Concrete,
        _owner: Owner,
        _object: u64,
        _site: (u32, u16),
        _value: (u64, Type),
        _miss: (),
    ) -> Option<()> {
        self.call("field_store_bound").then_some(())
    }
    fn entry_slot_store(
        &mut self,
        _stage: &mut Concrete,
        _site: u16,
        _value: u64,
        _miss: (),
    ) -> Option<()> {
        self.call("entry_slot_store").then_some(())
    }
    fn delete_property(
        &mut self,
        _stage: &mut Concrete,
        _base: u64,
        _key: u64,
        strict: bool,
        _miss: (),
    ) -> Option<(u64, ())> {
        self.call(if strict { "delete_strict" } else { "delete" })
            .then_some((ANSWER, ()))
    }
    fn index_get_host(
        &mut self,
        _stage: &mut Concrete,
        _base: u64,
        _key: u64,
        _miss: (),
    ) -> Option<u64> {
        self.call("index_get_host").then_some(ANSWER)
    }
}

impl ElementFrame<Concrete> for Host<'_> {}

impl crate::staged::AllocationFrame<Concrete> for Host<'_> {}

impl ArithFrame<Concrete> for Host<'_> {
    fn int_operand(
        &mut self,
        _stage: &mut Concrete,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        unreachable!("no numbers")
    }
    fn number_operand(
        &mut self,
        _stage: &mut Concrete,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Float64<u64>> {
        unreachable!("no numbers")
    }
    fn prove_number(
        &mut self,
        _stage: &mut Concrete,
        _register: Register,
        _miss: (),
    ) -> Option<()> {
        None
    }
    fn miss(&self) {}
    fn int_fact(&self) {}
    fn number_fact(&self) {}
}

impl NumericFrame<Concrete> for Host<'_> {}

/// The leaked op list of a plan, which a test holds for its whole run.
fn ops(list: Vec<IcOp<'static>>) -> &'static [IcOp<'static>] {
    Box::leak(list.into_boxed_slice())
}

/// An own read of `slot` of an object of `shape` that keeps `len` values.
fn own(shape: u32, slot: u16, len: usize) -> FieldPlan<'static> {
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
        heap.register_property_shape(shape, shape as usize, None);
    }
    heap
}

/// An object holding `values` in slots `0..`, and its exact shape.
fn object_of(heap: &mut Heap, values: &[Value]) -> (Value, u32) {
    let object = heap.alloc_object(Object::new(Value::NULL));
    for (index, value) in values.iter().enumerate() {
        heap.property_add(object, *value, index as u32 + 1);
    }
    let shape = heap.object(object).unwrap().exact_shape();
    (object, shape)
}

pub fn records(heap: &Heap) -> u64 {
    heap.object_record_base().map_or(0, |base| base as u64)
}

/// `plan` read from `object` on the concrete stage, by a frame that holds no proof.
fn read(heap: &Heap, plan: FieldPlan<'static>, object: Value) -> Option<Value> {
    let plans = Plans {
        read: plan,
        store: NO_STORE,
    };
    let mut frame = Host::new(records(heap), &plans, vec![0]);
    let mut stage = Concrete::reading(heap);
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
    let plans = Plans {
        read: FieldPlan::Host { atom: 1, site: 2 },
        store: StorePlan::Add,
    };
    let mut frame = Host::new(0, &plans, vec![Value::integer(1).to_bits(); 4]);
    frame.answers = answers;
    let mut stage = crate::staged::tests::stage();
    // Bind the same row family as the decoder before evaluating the host plan.
    let result = match operation {
        Operation::Delete { .. } => step_keyed(&mut stage, &mut frame, operation),
        _ => step_property(&mut stage, &mut frame, operation),
    };
    let word = match result {
        Step::Value(word) => Some(word),
        Step::Unresolved => None,
        Step::Control(_) => panic!("a property operation transfers no control"),
    };
    (word, frame.log)
}

/// `plan` read from `object` as register 1's owner, by a frame claiming `proven`; the word read
/// and the shapes its guards recorded.
fn read_owned_by(
    heap: &Heap,
    plan: FieldPlan<'static>,
    object: Value,
    proven: Option<u32>,
) -> (Option<Value>, Vec<u32>) {
    let plans = Plans {
        read: plan,
        store: NO_STORE,
    };
    let mut frame = Host::new(records(heap), &plans, vec![0]);
    frame.proven = proven;
    let mut stage = Concrete::reading(heap);
    let lookup = FieldLookup::Atom {
        atom: 0,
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
    (word, frame.proved)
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
    let plans = Plans {
        read: FieldPlan::Host { atom: 0, site: 0 },
        store: plan,
    };
    let mut frame = Host::new(records(heap), &plans, registers);
    let mut stage = Concrete::storing(&*heap);
    let word = match property::property_step_of::<KIND, _, _>(&mut stage, &mut frame, operation) {
        Step::Value(word) => Some(Value::from_bits(word)),
        _ => None,
    };
    (word, frame.log)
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
        atom: 7,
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
