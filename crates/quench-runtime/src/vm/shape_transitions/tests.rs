use super::*;
use crate::bytecode::Atom;
use crate::vm::{
    DEFAULT_SHAPE_ATTRIBUTES, DataAttributes, DictionaryTrigger, ROOT_SHAPE,
};

/// Pushes an add of `key` from the root shape and the dictionary shape that enters from
/// it, returning both ids.
fn push_add_and_dictionary(
    shapes: &mut Vec<Shape>,
    key: PropertyKey,
    attributes: DataAttributes,
) -> (ShapeId, ShapeId) {
    let root = ROOT_SHAPE;
    let facts = shapes[0].facts;
    let added = Shape::push(shapes, Shape::child(
        Some(root),
        ShapeTransition::Add {
            key,
            slot: quench_rows::SlotIndex::from_word(0),
            attributes: crate::vm::AddAttributes::data(attributes),
        },
        1,
        None,
        facts,
    ));
    let facts = shapes[added.index()].facts;
    let dictionary = Shape::push(shapes, Shape::child(
        Some(added),
        ShapeTransition::Dictionary {
            trigger: DictionaryTrigger::PropertyCount,
        },
        1,
        Some(DictionaryTrigger::PropertyCount),
        facts,
    ));
    (added, dictionary)
}

fn assert_restored_origin(dictionary: bool) {
    let mut shapes = Shape::table();
    let mut index = ShapeTransitionIndex::default();
    let root = ROOT_SHAPE;
    let attributes = DEFAULT_SHAPE_ATTRIBUTES.data().unwrap();
    let key = PropertyKey::string(Atom::from_raw(0));
    let (added, wrapped) = push_add_and_dictionary(&mut shapes, key, attributes);
    let child = if dictionary { wrapped } else { added };
    let add = ShapeTransitionKey::Add(key, crate::vm::AddAttributes::data(attributes));
    let vacant = index
        .entry(&shapes, root, shapes[added.index()].transition)
        .unwrap_err()
        .unwrap();
    index.insert(&mut shapes, vacant, child);
    assert!(index.slots().is_empty());
    assert_eq!(index.get(&shapes, root, add), Some(child));
    let second = PropertyKey::string(Atom::from_raw(1));
    let other = ShapeTransitionKey::Add(second, crate::vm::AddAttributes::data(attributes));
    assert_eq!(index.get(&shapes, root, other), None);
    let (sibling, _) = push_add_and_dictionary(&mut shapes, second, attributes);
    let vacant = index
        .entry(&shapes, root, shapes[sibling.index()].transition)
        .unwrap_err()
        .unwrap();
    index.insert(&mut shapes, vacant, sibling);
    assert_eq!(index.children().count(), 2);
    let restored =
        ShapeTransitionIndex::from_slots(&shapes, index.slots().iter().copied()).unwrap();
    assert!(!restored.excludes_chain_key(second));
    assert!(restored.excludes_chain_key(PropertyKey::string(Atom::from_raw(2))));
    assert_eq!(restored.get(&shapes, root, add), Some(child));
    assert_eq!(restored.get(&shapes, root, other), Some(sibling));
    assert_eq!(
        restored.get(&shapes, root, ShapeTransitionKey::FunctionName(Atom::from_raw(0))),
        None
    );
    assert!(
        ShapeTransitionIndex::from_slots(&shapes[..1], index.slots().iter().copied()).is_none()
    );
}

#[test]
fn restored_slots_keep_dictionary_origins() {
    assert_restored_origin(false);
    assert_restored_origin(true);
}
