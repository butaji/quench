pub(super) type ArenaInterpreter = super::Concrete<Arenas>;
use self::ArenaInterpreter as Concrete;
use super::*;
use crate::Value;
use crate::bytecode::Operand;
use crate::heap::{Cell, Heap, Object};
mod steps;

/// Arithmetic and control rows share the arena-capable interpreter frame.
/// Rows that address a fixture's records use that fixture's own heap instead.
pub(super) fn stage() -> Concrete {
    // Keep exactly the storage the stage borrows. A thread-local Heap would
    // retire dependencies after its thread-local reader registry can be gone.
    #[derive(Default)]
    struct Empty {
        values: crate::value_vec::ValueArena,
        extras: crate::heap::extras_arena::ExtrasArena,
        elements: crate::heap::ElementArena,
        environments: crate::heap::EnvironmentRuns,
    }
    thread_local! { static EMPTY: Empty = Empty::default(); }
    EMPTY.with(|a| {
        Concrete::over(Arenas::of(
            &a.values, 0, 0, &a.extras, &a.elements, &a.environments, 0, (0, 0, 0),
        ))
    })
}

/// The registers an allocation row reads from its window.
fn window_values(allocation: Allocation) -> i32 {
    match allocation {
        Allocation::ObjectLiteral { window, .. } | Allocation::Concat { window } => {
            i32::from(window.count)
        }
        Allocation::ObjectPair { .. } => 2,
        Allocation::RegExp {
            callee: Some(_), ..
        } => 1,
        Allocation::ArrayOf { elements, .. } => elements.registers().len() as i32,
        Allocation::Empty
        | Allocation::Array { .. }
        | Allocation::RegExp { .. }
        | Allocation::ConstArray { .. }
        | Allocation::Closure { .. }
        | Allocation::Template { .. } => 0,
    }
}

/// A concrete register frame: the interpreter keeps no facts about its registers. A heap
/// value whose cell decides its truthiness reads the cell through `heap`, as the lane does.
pub(super) struct ConcreteFrame<'a> {
    pub(super) registers: Vec<u64>,
    pub(super) heap: Option<&'a Heap>,
}

impl Frame<Concrete> for ConcreteFrame<'_> {
    type Fact = ();
    type Control = Edge;

    fn fact(&self, _register: Register) -> Self::Fact {}

    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        self.registers[usize::from(register)]
    }

    fn write(&mut self, _stage: &mut Concrete, register: Register, value: u64, _fact: Self::Fact) {
        self.registers[usize::from(register)] = value;
    }

    /// The test frame's activation holds no `this`.
    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        Value::DELETED.to_bits()
    }

    fn define_this(&mut self, _stage: &mut Concrete, destination: Register, this: u64) {
        self.registers[usize::from(destination)] = this;
    }

    fn constant(&mut self, _stage: &mut Concrete, constant: Constant) -> (u64, Self::Fact) {
        (constant.value.to_bits(), ())
    }

    fn truthiness(&mut self, stage: &mut Concrete, register: Register) -> Option<bool> {
        let value = Value::from_bits(self.read(stage, register));
        value.truthiness().or_else(|| {
            self.heap?
                .string(value)
                .map(|text| !text.units().is_empty())
        })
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
}

impl GlobalFrame<Concrete> for ConcreteFrame<'_> {}

impl EnvironmentFrame<Concrete> for ConcreteFrame<'_> {}
impl crate::staged::HostStepFrame<Concrete> for ConcreteFrame<'_> {}

impl crate::staged::CallFrame<Concrete> for ConcreteFrame<'_> {}

impl PropertyFrame<Concrete> for ConcreteFrame<'_> {
    type Plans = NoPlans;

    fn plans(&self) -> NoPlans {
        NoPlans
    }
}

impl ElementFrame<Concrete> for ConcreteFrame<'_> {}

impl ArithFrame<Concrete> for ConcreteFrame<'_> {
    fn int_operand(
        &mut self,
        stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        let register = operand
            .register_index()
            .expect("a numeric operand is a register");
        Some(
            crate::staged::Int32::checked(
                Value::from_bits(self.read(stage, register)),
                &quench_facts::fact_edge::FactEdge::at(quench_facts::fact_edge::EdgeEvent::Miss),
            )
                .expect("a proved int"),
        )
    }
    fn number_operand(
        &mut self,
        stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Float64<u64>> {
        let register = operand
            .register_index()
            .expect("a numeric operand is a register");
        Some(
            crate::staged::Float64::checked(
                Value::from_bits(self.read(stage, register)),
                &quench_facts::fact_edge::FactEdge::at(quench_facts::fact_edge::EdgeEvent::Miss),
            )
                .expect("a proved Number"),
        )
    }
    fn prove_number(&mut self, stage: &mut Concrete, register: Register, _miss: ()) -> Option<()> {
        Value::from_bits(self.read(stage, register))
            .as_number()
            .map(|_| ())
    }
    fn miss(&self) {}
    fn int_fact(&self) {}
    fn number_fact(&self) {}
}

impl NumericFrame<Concrete> for ConcreteFrame<'_> {}

/// The `typeof` name index the row defines for `value`, or `None` where it leaves for the
/// value's cell.
fn typeof_index_of(value: Value) -> Option<u64> {
    let mut stage = crate::staged::tests::stage();
    let mut frame = ConcreteFrame {
        registers: vec![value.to_bits(), 0],
        heap: None,
    };
    match step(
        &mut stage,
        &mut frame,
        Operation::TypeofIndex {
            destination: 1,
            source: 0,
        },
    ) {
        Step::Value(word) => {
            assert_eq!(frame.registers[1], word, "{value:?}");
            Some(word)
        }
        Step::Unresolved => None,
        Step::Control(_) => panic!("typeof transfers no control"),
    }
}

/// `typeof` of every value its own word decides names what the interpreter names, and a heap
/// value (whose cell decides, the IsHTMLDDA object included) is left to the host.
#[test]
fn staged_typeof_index_names_every_immediate_and_leaves_heap_values() {
    let name = |text: &str| crate::bytecode::typeof_name_index(text).map(|index| index as u64);
    let mut heap = Heap::new();
    let object = heap.alloc_object(Object::new(Value::NULL));
    let text = heap.alloc_string("x".into());
    let cases = [
        (Value::number(0.0), "number"),
        (Value::number(-0.0), "number"),
        (Value::number(1.5), "number"),
        (Value::number(f64::NAN), "number"),
        (Value::number(f64::INFINITY), "number"),
        (Value::integer(0), "number"),
        (Value::integer(i32::MIN), "number"),
        (Value::integer(7), "number"),
        (Value::TRUE, "boolean"),
        (Value::FALSE, "boolean"),
        (Value::NULL, "object"),
        (Value::UNDEFINED, "undefined"),
        (Value::DELETED, "undefined"),
    ];
    for (value, expected) in cases {
        assert_eq!(typeof_index_of(value), name(expected), "{value:?}");
    }
    assert_eq!(typeof_index_of(object), None);
    assert_eq!(typeof_index_of(text), None);
}

/// The edge a `JumpIf` takes on the concrete stage for `value`.
fn jump_if_edge(value: Value, taken: bool, heap: &Heap) -> Edge {
    let mut stage = Concrete::reading(heap);
    let mut frame = ConcreteFrame {
        registers: vec![value.to_bits()],
        heap: Some(heap),
    };
    match step(
        &mut stage,
        &mut frame,
        Operation::JumpIf {
            register: 0,
            taken,
            truth: super::TruthRule::Coercive,
        },
    ) {
        Step::Control(edge) => edge,
        Step::Unresolved => panic!("{value:?} needs its cell, which the frame bound"),
        Step::Value(_) => panic!("a jump produces no value"),
    }
}

impl crate::staged::AllocationFrame<Concrete> for ConcreteFrame<'_> {
    /// A frame with a heap allocates the value `window_values` names: the number of registers
    /// the allocation reads, written to the destination.
    fn allocate_value(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        self.heap?;
        let value = Value::integer(window_values(allocation)).to_bits();
        self.registers[usize::from(destination)] = value;
        Some(value)
    }
}
