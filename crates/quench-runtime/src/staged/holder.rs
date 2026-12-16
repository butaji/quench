//! A method read through a prototype hint (`Vm::holder_hint_hit`) as a staged row: a receiver
//! of one exact shape and prototype link reads the value the hint recorded. The guard word and
//! value are per-site operands; the hint's dependency on the prototype's values retires the code
//! that holds it, so the row tests no watch. The hint's site rests on the prototype's shape, which a
//! write retires at the write (`prototype_values::retire`, which the hint's record subscribes to).

/// The row is defined with the inline caches' ops (`IcOp::Held`), whose home is `ic`.
#[cfg(not(stencil_build))]
use super::ic::{Reached, holder_read};

#[cfg(not(stencil_build))]
/// The interpreter's reading of `holder_read`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn concrete_holder_read(
    record: &crate::heap::Object,
    guard: u64,
    value: crate::Value,
) -> Option<crate::Value> {
    let mut stage = super::Concrete::new();
    holder_read(
        &mut stage,
        &Reached::bare(record as *const crate::heap::Object as u64),
        guard,
        value.to_bits(),
        (),
    )
    .map(crate::Value::from_bits)
}

#[cfg(not(stencil_build))]
/// The interpreter's reading of `own_constant_read` for the object part `record`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn concrete_own_constant_read(
    record: &crate::heap::Object,
    expected: u64,
    value: crate::Value,
) -> Option<crate::Value> {
    let mut stage = super::Concrete::new();
    super::ic::own_constant_read(
        &mut stage,
        record as *const crate::heap::Object as u64,
        expected,
        value.to_bits(),
        (),
    )
    .map(crate::Value::from_bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;
    use crate::heap::{Heap, Object, ProtoLink};
    use crate::staged::stage::Stage;

    #[test]
    fn a_holder_read_needs_the_shape_and_the_link() {
        let mut heap = Heap::new();
        heap.register_property_shape(1, 1, None);
        let prototype = heap.alloc_object(Object::new(Value::NULL));
        let object = heap.alloc_object(Object::new(prototype));
        heap.property_add(object, Value::integer(1), 1);
        let record = heap.object(object).unwrap();
        let guard = record.guard_word();
        let header = crate::heap::layouts::word(guard as u32);
        assert_eq!(guard as u32, record.hint_layout().raw());
        assert_eq!(
            header as u32 & !crate::staged::ic::FORM_BITS,
            record.exact_shape()
        );
        assert_eq!(
            (header >> u32::BITS) as u32 & ProtoLink::of(prototype).bits(),
            ProtoLink::of(prototype).bits()
        );
        let hint = Value::integer(42);
        let read = |guard| concrete_holder_read(record, guard, hint);
        assert_eq!(read(guard), Some(hint));
        assert_eq!(read(guard + (1 << u32::BITS)), None, "another shape");
        assert_eq!(read(guard ^ 1), None, "another prototype");
    }

    #[test]
    fn an_own_constant_read_needs_the_record_itself() {
        let mut heap = Heap::new();
        heap.register_property_shape(1, 1, None);
        let first = heap.alloc_object(Object::new(Value::NULL));
        let second = heap.alloc_object(Object::new(Value::NULL));
        heap.property_add(first, Value::integer(1), 1);
        heap.property_add(second, Value::integer(1), 1);
        let (one, other) = (heap.object(first).unwrap(), heap.object(second).unwrap());
        assert_eq!(one.guard_word(), other.guard_word(), "one layout");
        let expected = one as *const Object as u64;
        let value = Value::integer(42);
        let read = |record: &Object| concrete_own_constant_read(record, expected, value);
        assert_eq!(read(one), Some(value));
        assert_eq!(read(other), None, "another object of the layout");
    }

    /// The row's operands are holes in a fixed order: guard, value.
    #[test]
    fn the_holder_read_leaves_its_operands_as_holes() {
        let run = |guard, value| {
            let mut stage = crate::staged::trace::Trace::default();
            let record = stage.constant(0);
            holder_read(&mut stage, &Reached::bare(record), guard, value, ());
            (stage.ops, stage.holes)
        };
        let (first, holes) = run(3, 7);
        let (second, other) = run(4, 8);
        assert_eq!(first, second);
        assert_eq!(holes, [3, 7]);
        assert_eq!(other, [4, 8]);
    }
}
