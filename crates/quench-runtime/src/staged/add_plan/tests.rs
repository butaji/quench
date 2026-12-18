use super::*;
use crate::Value;
use crate::heap::Object;

/// A heap that knows the shapes 1 to `shapes`, each of as many slots as its number, and an
/// object of none (shape 0).
fn heap_of(shapes: u32) -> (Heap, Value) {
    let mut heap = Heap::new();
    for shape in 1..=shapes {
        let shape = ShapeId::from_raw(shape);
        heap.register_property_shape(shape, shape.index(), None);
    }
    let object = heap.alloc_object(Object::new(Value::NULL));
    (heap, object)
}

/// The edge `len` to `len + 1` as a site records it from `object`, whose layout, renumbered to
/// shape `len`, is the one the site guards.
fn transition_of(heap: &Heap, object: Value, len: u32) -> Transition {
    let before =
        Object::layout_with_shape(heap.object(object).expect("an object").layout_id(), ShapeId::from_raw(len));
    Transition {
        before: ShapeId::from_raw(len),
        after: ShapeId::from_raw(len + 1),
        slot: len as u16,
        layouts: [before, Object::layout_with_shape(before, ShapeId::from_raw(len + 1))],
    }
}

/// `object` as the edge's proof of a direct object record.
fn direct(object: Value) -> quench_edge::Value<quench_edge::DirectObject> {
    quench_edge::Value::<quench_edge::DirectObject>::prove(object.edge())
        .expect("a direct object")
}

/// The row's add of `value` to `object` by `transition`.
fn add_by(
    heap: &mut Heap,
    object: quench_edge::Value<quench_edge::DirectObject>,
    transition: Transition,
    value: Value,
) -> bool {
    let id = object.record();
    let Some(form) = transition.form() else {
        return false;
    };
    // SAFETY: a live record of the heap; the row proves its layout.
    unsafe { concrete_add_property(heap, id, transition, form, value) }
}

/// The row's add of `value` as the `len`th property of `object`, by the edge `len` to `len + 1`
/// recorded from `object` itself.
fn add(heap: &mut Heap, object: Value, len: u32, value: Value) -> bool {
    let transition = transition_of(heap, object, len);
    add_by(heap, direct(object), transition, value)
}

fn shape_of(heap: &Heap, object: Value) -> ShapeId {
    heap.object(object).expect("an object").exact_shape()
}

fn read(heap: &Heap, object: Value, slot: u16) -> Option<Value> {
    let shape = shape_of(heap, object);
    // SAFETY: a live record of its exact shape, whose slot it holds.
    unsafe {
        crate::staged::concrete_own_field_hit(
            heap.object(object).expect("an object"),
            heap,
            shape,
            slot,
        )
    }
}

/// The compiled site's reading (`site_add`): the object word must name a direct object, and a chained
/// add holds only for receivers whose prototype link is the proved one.
#[test]
fn a_site_add_tests_the_object_word_and_the_prototype_link() {
    use super::super::add::site_add;
    let (mut heap, object) = heap_of(2);
    let link = u64::from(heap.object(object).expect("an object").proto_link().bits());
    let before = heap.object(object).expect("an object").layout_id();
    let edge = Edge {
        before: u64::from(before.raw()),
        after: u64::from(Object::layout_with_shape(before, ShapeId::from_raw(1)).raw()),
        slot: 0,
    };
    let run = |heap: &mut Heap, word: Value, link: Option<u64>| {
        let mut stage = Concrete::storing(heap);
        site_add(
            &mut stage,
            word.to_bits(),
            (edge, link),
            Form::Packed,
            Value::integer(4).to_bits(),
            (),
        )
        .is_some()
    };
    assert!(
        !run(&mut heap, Value::integer(3), None),
        "an int word names no object"
    );
    assert!(!run(&mut heap, object, Some(link ^ 1)), "another prototype");
    assert_eq!(shape_of(&heap, object).raw(), 0, "a leave changes nothing");
    assert!(run(&mut heap, object, Some(link)));
    assert_eq!(
        (shape_of(&heap, object).raw(), read(&heap, object, 0)),
        (1, Some(Value::integer(4)))
    );
}

#[test]
fn the_form_is_a_fact_of_the_slot() {
    let form = |slot| {
        Transition {
            before: ShapeId::from_raw(0),
            after: ShapeId::from_raw(0),
            slot,
            layouts: [LayoutId::from_raw(0); 2],
        }
        .form()
    };
    assert_eq!(
        (form(0), form(1), form(2), form(3)),
        (
            Some(Form::Packed),
            Some(Form::Either),
            Some(Form::Arena),
            Some(Form::Arena)
        )
    );
    assert_eq!(
        (form(4), form(5), form(6), form(7)),
        (None, Some(Form::Arena), None, Some(Form::Arena))
    );
}

#[test]
fn a_packed_add_takes_narrow_values_and_moves_to_the_after_shape() {
    let (mut heap, object) = heap_of(3);
    assert!(add(&mut heap, object, 0, Value::integer(7)));
    assert!(add(&mut heap, object, 1, Value::NULL));
    assert_eq!(shape_of(&heap, object).raw(), 2);
    assert_eq!(
        (read(&heap, object, 0), read(&heap, object, 1)),
        (Some(Value::integer(7)), Some(Value::NULL))
    );
    assert!(
        !add(&mut heap, object, 2, Value::integer(1)),
        "the inline halves are full and the storage is no arena range"
    );
    assert_eq!(shape_of(&heap, object).raw(), 2, "a leave changes nothing");
}

#[test]
fn a_value_with_no_narrow_form_leaves_a_packed_add() {
    let (mut heap, object) = heap_of(1);
    assert!(!add(&mut heap, object, 0, Value::number(1.5)));
    assert_eq!(shape_of(&heap, object).raw(), 0);
}

#[test]
fn an_arena_add_takes_any_value_while_its_range_has_room() {
    let (mut heap, object) = heap_of(5);
    for shape in 1..=3 {
        heap.property_add(object, Value::integer(shape as i32), ShapeId::from_raw(shape));
    }
    assert!(add(&mut heap, object, 3, Value::number(1.5)));
    assert_eq!(
        (shape_of(&heap, object).raw(), read(&heap, object, 3)),
        (4, Some(Value::number(1.5)))
    );
    assert_eq!(
        read(&heap, object, 2),
        Some(Value::integer(3)),
        "the values before it stay"
    );
    assert!(
        !add(&mut heap, object, 4, Value::integer(1)),
        "the range of four is full: the VM grows it"
    );
    assert_eq!(shape_of(&heap, object).raw(), 4);
}

#[test]
fn an_add_leaves_for_another_shape_integrity_or_extras() {
    let (mut heap, object) = heap_of(2);
    let (first, other) = (
        transition_of(&heap, object, 0),
        transition_of(&heap, object, 1),
    );
    assert!(
        !add_by(&mut heap, direct(object), other, Value::integer(1)),
        "the object is of another shape"
    );
    heap.object_mutation(object)
        .expect("an object")
        .set_integrity(crate::heap::mutation::Integrity::Extensible(false));
    assert!(
        !add_by(&mut heap, direct(object), first, Value::integer(1)),
        "a non-extensible object takes no property"
    );
    heap.object_mutation(object)
        .expect("an object")
        .set_integrity(crate::heap::mutation::Integrity::Extensible(true));
    heap.object_mutation(object)
        .expect("an object")
        .mark_as_prototype();
    assert!(
        !add_by(&mut heap, direct(object), first, Value::integer(1)),
        "a prototype keeps extras and shape readers"
    );
    assert_eq!(shape_of(&heap, object).raw(), 0);
}
