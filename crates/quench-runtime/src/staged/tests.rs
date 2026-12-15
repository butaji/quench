pub(super) type ArenaInterpreter = super::Concrete<Arenas>;
use self::ArenaInterpreter as Concrete;

/// The interpreter's stage over no arenas: the stage a test runs a row on where it resolves no arena id.
pub(crate) fn stage() -> ArenaInterpreter {
    Concrete::over(Arenas::default())
}

/// The interpreter's stage over no arena bases (`Concrete::new`): where a row resolves no arena id.
pub(crate) fn bare_stage() -> super::Concrete {
    super::Concrete::new()
}

/// One row run on `stage` over `frame`.
pub(crate) fn run_step(
    frame: &mut crate::staged::test_frame::TestFrame<'_>,
    operation: crate::staged::Operation<u64, ()>,
) -> crate::staged::Step<u64, crate::staged::Edge> {
    crate::staged::step(&mut stage(), frame, operation)
}
use super::*;
use crate::Value;
use crate::bytecode::Operand;
use crate::heap::{Cell, Heap, Object};
use crate::staged::test_frame::{TestFrame, concrete};
mod row_laws;
mod steps;

/// The `typeof` name index the row defines for `value`, or `None` where it leaves for the
/// value's cell.
fn typeof_index_of(value: Value) -> Option<u64> {
    let mut stage = crate::staged::tests::stage();
    let mut frame = concrete(vec![value.to_bits(), 0], None);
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
    let mut frame = concrete(vec![value.to_bits()], Some(heap));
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
