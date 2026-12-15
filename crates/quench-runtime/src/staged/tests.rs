use super::*;
use crate::Value;
use crate::bytecode::Operand;
use crate::heap::{Cell, Heap, Object};
mod steps;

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

pub(super) type ConcreteFrame<'a> = super::registers::Registers<Option<&'a Heap>>;
impl super::registers::Inputs<Concrete> for Option<&Heap> {
    type Control = Edge;
    fn miss(&self) {}
    fn edge(&self, condition: Option<bool>) -> Edge {
        if condition == Some(false) { Edge::Following } else { Edge::Target }
    }
    fn truth(&self, _: &mut Concrete, word: u64) -> Option<bool> {
        let value = Value::from_bits(word);
        value.truthiness().or_else(|| {
            self.as_ref()?.string(value).map(|text| !text.units().is_empty())
        })
    }
}

/// The `typeof` name index the row defines for `value`, or `None` where it leaves for the
/// value's cell.
fn typeof_index_of(value: Value) -> Option<u64> {
    let mut stage = Concrete::new(std::ptr::null());
    let mut frame = ConcreteFrame {
        registers: vec![value.to_bits(), 0],
        inputs: None,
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
            Some(Value::from_bits(word).as_int().expect("tagged name index") as u64)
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
    let mut stage = Concrete::new(std::ptr::null());
    let mut frame = ConcreteFrame {
        registers: vec![value.to_bits()],
        inputs: Some(heap),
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
        self.inputs?;
        let value = Value::integer(window_values(allocation)).to_bits();
        self.registers[usize::from(destination)] = value;
        Some(value)
    }
}
