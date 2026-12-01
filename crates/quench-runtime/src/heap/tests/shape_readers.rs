//! Heap and collector tests: shape readers.

use super::*;
use crate::code_dependencies::DependentCode;

#[test]
fn shape_departures_retire_readers_through_each_storage_path() {
    use crate::{
        code_dependencies::{DependentCode, SlotDependency},
        typed_ir::Type,
    };
    struct Reader(std::cell::Cell<bool>);
    impl DependentCode for Reader {
        fn is_published(&self) -> bool {
            self.0.get()
        }
        fn retire(&self) {
            self.0.set(false);
        }
    }
    #[derive(Clone, Copy, Debug)]
    enum Change {
        Shape,
        Replace,
        Copy,
        Append,
        Remap,
    }
    for change in [
        Change::Shape,
        Change::Replace,
        Change::Copy,
        Change::Append,
        Change::Remap,
    ] {
        for inline in [false, true] {
            let mut heap = Heap::new();
            heap.track_slot_representations(&[(0, None), (1, None), (1, None), (2, Some((1, 1)))]);
            let (storage, values) = heap.initial_object_storage(1, &[Value::integer(1)], inline);
            let object =
                heap.alloc_object(Object::with_property_storage(Value::NULL, storage, values));
            let reader: Rc<dyn DependentCode> = Rc::new(Reader(std::cell::Cell::new(true)));
            assert!(heap.subscribe_slot(
                SlotDependency {
                    shape: 1,
                    slot: 0,
                    ty: Type::INT32
                },
                &reader
            ));
            let unrelated: Rc<dyn DependentCode> = Rc::new(Reader(std::cell::Cell::new(true)));
            assert!(heap.properties.subscribe_shape(2, &unrelated));
            // No departure: a repeated shape and storage descriptor preserve the
            // shape assumption (physical storage needs its own proof).
            heap.set_object_shape(object, 1);
            let (data, arena) = heap.object_and_arena_mut(object).unwrap();
            data.set_properties(data.properties(), arena);
            assert!(reader.is_published());
            match change {
                Change::Shape => heap.set_object_shape(object, 2),
                Change::Replace => {
                    heap.initialize_object_properties(object, 2, &[Value::integer(3)])
                }
                Change::Copy => {
                    let source =
                        heap.alloc_object_with_properties(Value::NULL, 2, &[Value::integer(3)]);
                    let source = heap.object(source).unwrap().clone();
                    assert!(heap.copy_property_storage(&source, object));
                }
                Change::Append => heap.property_add(object, Value::integer(3), 3),
                Change::Remap => heap.remap_live_object_shapes(
                    &[0, 2, 1, 3],
                    &[(0, None), (1, None), (1, None), (2, Some((2, 1)))],
                ),
            }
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
    }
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
        heap.alloc_array(ArrayObject::new(object, Vec::<Value>::new()))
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
    use crate::{
        code_dependencies::{DependentCode, SlotDependency},
        typed_ir::Type,
    };
    let reader: Rc<dyn DependentCode> = Rc::new(PublicationReader(std::cell::Cell::new(true)));
    assert!(heap.subscribe_slot(
        SlotDependency {
            shape: 1,
            slot: 0,
            ty: Type::INT32
        },
        &reader
    ));
    reader
}
