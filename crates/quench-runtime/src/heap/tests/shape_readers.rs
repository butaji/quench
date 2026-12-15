//! Heap and collector tests: shape readers.

use super::*;
use crate::{
    code_dependencies::{DependentCode, SlotDependency},
    typed_ir::Type,
};
use quench_edge::ShapeId;
use crate::code_dependencies::subscribe_stamps;

/// Records `shape`'s departures on `reader`, as a publication does (`Heap::record_shape`).
fn subscribe_shape(heap: &Heap, shape: u32, reader: &Rc<dyn DependentCode>) -> bool {
    heap.record_shape(ShapeId::from_raw(shape)).is_some_and(|stamp| subscribe_stamps(&[stamp], reader))
}

/// Records a slot's observation on `reader` (`Heap::record_slot_observation`).
fn subscribe_observation(heap: &Heap, dependency: SlotDependency, reader: &Rc<dyn DependentCode>) -> bool {
    heap.record_slot_observation(dependency).is_some_and(|stamp| subscribe_stamps(&[stamp], reader))
}

#[test]
fn shape_departures_retire_readers_through_each_storage_path() {
    for change in [
        Change::Shape,
        Change::Replace,
        Change::Copy,
        Change::Append,
        Change::Remap,
    ] {
        for inline in [false, true] {
            check_shape_departure(change, inline);
        }
    }
}

/// How a shape departs from the one a reader assumed: the object's shape changes, or its
/// storage is replaced, copied, appended to or remapped.
#[derive(Clone, Copy, Debug)]
enum Change {
    Shape,
    Replace,
    Copy,
    Append,
    Remap,
}

/// Applies `change` to `object`, whose shape is 1 and whose storage the reader assumes.
fn apply_departure(heap: &mut Heap, object: Value, change: Change) {
    match change {
        Change::Shape => heap.set_object_shape(object, 2),
        Change::Replace => heap.initialize_object_properties(object, 2, &[Value::integer(3)]),
        Change::Copy => {
            let source = heap.alloc_object_with_properties(Value::NULL, 2, &[Value::integer(3)]);
            assert!(heap.copy_property_storage(source, object));
        }
        Change::Append => heap.property_add(object, Value::integer(3), 3),
        Change::Remap => heap.remap_live_object_shapes(
            &[0, 2, 1, 3],
            &[(0, None), (1, None), (1, None), (2, Some((2, 1)))],
        ),
    }
}

/// Checks that `change` retires the reader of shape 1's slot 0, in inline or out-of-line
/// storage, and that only a remap leaves the reader of the unrelated shape 2 published.
fn check_shape_departure(change: Change, inline: bool) {
    let mut heap = Heap::new();
    heap.track_slot_representations(&[(0, None), (1, None), (1, None), (2, Some((1, 1)))]);
    let (storage, values) = heap.initial_object_storage(1, &[Value::integer(1)], inline);
    let object = heap.alloc_object_with_storage(Value::NULL, storage, values);
    let reader = subscribe_publication_reader(&mut heap);
    let unrelated: Rc<dyn DependentCode> = Rc::new(PublicationReader(std::cell::Cell::new(true)));
    assert!(subscribe_shape(&heap, 2, &unrelated));
    // No departure: a repeated shape and storage descriptor preserve the
    // shape assumption (physical storage needs its own proof).
    heap.set_object_shape(object, 1);
    let (data, arena, extras) = heap.object_and_arena_mut(object).unwrap();
    data.set_properties(data.properties(), arena);
    assert!(reader.is_published());
    apply_departure(&mut heap, object, change);
    assert!(!reader.is_published(), "{change:?}, inline={inline}");
    assert_eq!(
        unrelated.is_published(),
        !matches!(change, Change::Remap),
        "{change:?}"
    );
    assert_eq!(
        heap.object(object).unwrap().shape(),
        if matches!(change, Change::Append) {
            3
        } else {
            2
        }
    );
}

struct PublicationReader(std::cell::Cell<bool>);
impl DependentCode for PublicationReader {
    fn is_published(&self) -> bool {
        self.0.get()
    }
    fn retire(&self) {
        self.0.set(false);
    }
}
#[derive(Clone, Copy, Debug)]
enum PublicationFamily {
    Array,
    Function,
    Promise,
    Iterator,
    Date,
}

/// Allocates the family's value around `object`: arrays, iterators and functions through their record
/// paths, every other family through a cell, with `generic` choosing the generic cell allocator.
fn publish_family(
    heap: &mut Heap,
    family: PublicationFamily,
    generic: bool,
    object: Object,
) -> Value {
    if let PublicationFamily::Array = family {
        heap.alloc_new_array(object, Vec::<Value>::new())
    } else if let PublicationFamily::Iterator = family {
        heap.alloc_iterator(IteratorRecord {
            object,
            source: Value::NULL,
            kind: IteratorKind::Array,
            index: 0,
            done: false,
            ext: IteratorExt::default(),
        })
    } else if let PublicationFamily::Function = family {
        heap.alloc_function(
            FunctionRecord {
                object,
                env: Value::NULL,
                kind: FunctionKind::User(crate::vm::ProgramId::MAIN, 0),
            }
            .with_realm(Value::NULL),
        )
    } else {
        publish_cell(heap, family, generic, object)
    }
}
/// Allocates a family's cell around `object`, through the generic cell allocator when `generic`.
fn publish_cell(
    heap: &mut Heap,
    family: PublicationFamily,
    generic: bool,
    object: Object,
) -> Value {
    let cell = match family {
        PublicationFamily::Array => unreachable!("an array is allocated as a record"),
        PublicationFamily::Promise => Cell::Promise(Box::new(PromiseCell {
            object,
            record: PromiseRecord::pending(None.into()),
        })),
        PublicationFamily::Function => {
            unreachable!("a function is allocated as a record")
        }
        PublicationFamily::Iterator => {
            unreachable!("an iterator is allocated as a record")
        }
        PublicationFamily::Date => Cell::Date {
            object: Box::new(object),
            milliseconds: 0.0,
        },
    };
    if generic {
        heap.alloc_cell(cell)
    } else {
        match cell {
            Cell::Promise(promise) => heap.alloc_promise(*promise),
            cell => heap.alloc(cell),
        }
    }
}

#[test]
fn named_property_publication_retires_readers_for_every_record_family() {
    use crate::typed_ir::Type;
    for family in [
        PublicationFamily::Array,
        PublicationFamily::Function,
        PublicationFamily::Promise,
        PublicationFamily::Iterator,
        PublicationFamily::Date,
    ] {
        for generic in [false, true] {
            let mut heap = Heap::new();
            heap.track_slot_representations(&[(0, None), (1, None)]);
            heap.alloc_object_with_properties(Value::NULL, 1, &[Value::integer(1)]);
            let reader = subscribe_publication_reader(&mut heap);
            // Construct storage without publishing it: the publication boundary
            // must admit its contents, regardless of the allocator's fast path.
            let value = Value::number(0.5);
            let (properties, inline) = heap.initial_object_storage(1, &[value], false);
            let object = Object::with_property_storage(Value::NULL, properties, inline);
            // Arrays, iterators and functions have no cell: their records are allocated directly, both ways.
            let published = publish_family(&mut heap, family, generic, object);
            assert!(!reader.is_published(), "{family:?}, generic={generic}");
            assert_eq!(heap.slot_type(1, 0), Type::NUMBER);
            assert_eq!(
                heap.property_get(heap.object(published).unwrap(), 0),
                Some(value)
            );
            assert_eq!(heap.unrepresented_slots(), 0);
            heap.track_slot_representations(&[(0, None), (1, None)]);
            assert_eq!(
                heap.slot_type(1, 0),
                Type::NUMBER,
                "census includes {family:?}"
            );
        }
    }
}

fn subscribe_publication_reader(heap: &mut Heap) -> Rc<dyn DependentCode> {
    let reader: Rc<dyn DependentCode> = Rc::new(PublicationReader(std::cell::Cell::new(true)));
    assert!(heap.subscribe_slot(
        SlotDependency {
            shape: ShapeId::from_raw(1),
            slot: 0,
            ty: Type::INT32,
            layout: None,
        },
        &reader
    ));
    reader
}

/// Exercise the actual property write. A cached value, its native reader
/// and a live execution must all notice replacement on the same holder.
#[test]
fn replacing_a_held_value_retires_only_its_readers() {
    for prototype in [false, true] {
        check_held_write(prototype);
    }
}

fn check_held_write(prototype: bool) {
    use crate::code_dependencies::{Invalidation, PublishedCode};
    let mut heap = Heap::new();
    heap.track_slot_representations(&[(0, None), (1, None), (1, None)]);
    let [holder, control] = [1, 2].map(|shape| {
        let object = heap.alloc_object_with_properties(Value::NULL, shape, &[Value::integer(1)]);
        if prototype {
            heap.mark_prototype(object);
        } else {
            heap.mark_own_constant(object).unwrap();
        }
        let shape = heap.object(object).unwrap().exact_shape();
        let watch = crate::heap::watch_prototype_values(shape).unwrap();
        let flag = Invalidation::default();
        let code = Rc::new(PublishedCode::with_invalidation(object, flag.clone()));
        let reader: Rc<dyn DependentCode> = code.clone();
        assert!(subscribe_stamps(&[crate::heap::record_prototype_values(shape)], &reader));
        (object, watch, flag, code)
    });
    let (object, watch, flag, code) = holder;
    let layout = prototype.then(|| hold_layout(&heap, object));
    let active = code.lease().unwrap();
    assert!(watch.is_published() && !flag.is_set());
    heap.property_set(object, 0, Value::integer(2));
    assert!(flag.is_set() && !watch.is_published());
    assert!(code.lease().is_none());
    assert_eq!(*active, object);
    if let Some(layout) = layout {
        assert!(layout.is_published());
        heap.set_object_shape(object, 2);
        assert!(!layout.is_published());
    }
    let (other, watch, flag, code) = control;
    assert!(watch.is_published() && !flag.is_set());
    assert_eq!(*code.lease().unwrap(), other);
    heap.property_set(other, 0, Value::integer(2));
    assert!(flag.is_set() && !watch.is_published());
}

/// A value replacement preserves this proof until the prototype changes layout.
fn hold_layout(heap: &Heap, object: Value) -> Rc<dyn DependentCode> {
    let subject = heap.object(object).unwrap().watched_subject().unwrap();
    let reader: Rc<dyn DependentCode> = crate::code_dependencies::new_dependency();
    assert!(heap.dependencies().hold_layouts(&[subject], &reader));
    reader
}

#[test]
fn an_unchanged_slot_cannot_republish_a_departed_referent_shape() {
    let mut heap = Heap::new();
    let layouts = [(0, None), (1, None), (0, None), (0, None), (1, None)];
    heap.register_shape_layouts(&layouts);
    let target = heap.alloc_object_with_properties(Value::NULL, 2, &[]);
    heap.alloc_object_with_properties(Value::NULL, 1, &[target]);
    let stable = heap.alloc_object_with_properties(Value::NULL, 3, &[]);
    heap.alloc_object_with_properties(Value::NULL, 4, &[stable]);
    heap.track_slot_representations(&layouts);
    let dependency = SlotDependency {
        shape: ShapeId::from_raw(1),
        slot: 0,
        ty: Type::direct_object(ShapeId::from_raw(2)),
        layout: heap.slot_layout(1, 0),
    };
    let reader: Rc<dyn DependentCode> = crate::code_dependencies::new_dependency();
    assert!(subscribe_observation(&heap, dependency, &reader));
    assert!(subscribe_shape(&heap, 2, &reader));
    heap.set_object_shape(target, 3);
    assert_eq!(heap.slot_type(4, 0), Type::direct_object(ShapeId::from_raw(3)));
    assert!(!reader.is_published());
    let later: Rc<dyn DependentCode> = crate::code_dependencies::new_dependency();
    assert!(!subscribe_observation(&heap, dependency, &later));
    assert_eq!(heap.slot_type(1, 0), Type::DIRECT_OBJECT_FAMILY);
    assert_eq!(heap.slot_layout(1, 0), None);
    assert_eq!(heap.unrepresented_slots(), 0);
    heap.track_slot_representations(&layouts);
    assert_eq!(heap.slot_type(1, 0), Type::direct_object(ShapeId::from_raw(3)));
    assert_eq!(heap.unrepresented_slots(), 0);
}

#[test]
fn a_prototype_relink_revokes_only_the_referent_layout() {
    let mut heap = Heap::new();
    let layouts = [(0, None), (1, None), (0, None)];
    heap.register_shape_layouts(&layouts);
    let target = heap.alloc_object_with_properties(Value::NULL, 2, &[]);
    heap.alloc_object_with_properties(Value::NULL, 1, &[target]);
    let parent = heap.alloc_object(plain_object());
    heap.mark_prototype(parent);
    heap.track_slot_representations(&layouts);
    let original = SlotDependency {
        shape: ShapeId::from_raw(1),
        slot: 0,
        ty: Type::direct_object(ShapeId::from_raw(2)),
        layout: heap.slot_layout(1, 0),
    };
    assert!(original.layout.is_some());
    let reader: Rc<dyn DependentCode> = crate::code_dependencies::new_dependency();
    assert!(subscribe_observation(&heap, original, &reader));
    assert!(subscribe_shape(&heap, 2, &reader));
    heap.object_mutation(target).unwrap().set_prototype(parent);
    assert!(!reader.is_published());
    assert_eq!(heap.slot_type(1, 0), original.ty);
    assert_eq!(heap.slot_layout(1, 0), None);
    let later: Rc<dyn DependentCode> = crate::code_dependencies::new_dependency();
    assert!(!subscribe_observation(&heap, original, &later));
    let current = SlotDependency { layout: None, ..original };
    assert!(subscribe_observation(&heap, current, &later));
}
