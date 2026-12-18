use super::*;

#[test]
fn the_layout_names_the_prefix_fields_of_a_boxed_view_record() {
    let record = super::super::cell::BufferViewObject {
        native: NativeView::default(),
        object: super::super::Object::new(crate::value::Value::NULL),
        offset: 0,
    };
    let layout = NATIVE_TYPED_ARRAY_LAYOUT;
    let at = |offset: usize| (std::ptr::from_ref(&record).addr() + offset) as *const u8;
    assert_eq!(
        std::ptr::from_ref(&record.native).addr(),
        std::ptr::from_ref(&record).addr(),
        "the prefix is first"
    );
    assert_eq!(
        at(layout.kind_offset),
        std::ptr::from_ref(&record.native.kind)
    );
    assert_eq!(
        at(layout.detached_offset),
        std::ptr::from_ref(&record.native.detached)
    );
    assert_eq!(
        at(layout.unshared_offset),
        std::ptr::from_ref(&record.native.unshared)
    );
    assert_eq!(
        at(layout.data_offset),
        std::ptr::from_ref(&record.native.data).cast()
    );
    assert_eq!(
        at(layout.length_offset),
        std::ptr::from_ref(&record.native.length).cast()
    );
    assert_eq!(
        at(layout.stamp_offset),
        std::ptr::from_ref(&record.native.stamp).cast()
    );
}

#[test]
fn a_typed_array_registered_by_slot_leaves_its_entry_when_its_record_goes() {
    let mut table = TypedViewTable::default();
    assert_eq!(table.directory().1, 0);
    let mut view = Box::new(NativeView::typed(TypedArrayKind::Float64));
    let slot = PAGE_ENTRIES as u32 + 7;
    table.register(slot, &mut view);
    assert_eq!(table.directory().1, 2, "the pages up to the slot's");
    let entry = || unsafe {
        (table.directory().0.add(1).read() as *const usize)
            .add(7)
            .read()
    };
    assert_eq!(entry(), std::ptr::from_ref(&*view).addr());
    assert_eq!(view.kind(), TypedArrayKind::Float64);
    let copy = view.clone();
    drop(copy);
    assert_ne!(entry(), 0, "an unregistered copy leaves the entry");
    drop(view);
    assert_eq!(entry(), 0);
}

#[test]
fn a_view_is_addressable_only_from_its_publication_until_it_is_retracted() {
    let mut bytes = [0_u8; 16];
    let mut view = NativeView::default();
    assert_eq!(view.detached, 1, "a new view is unpublished");
    view.publish(bytes.as_mut_ptr(), 2, true);
    assert_eq!(
        (view.detached, view.unshared, view.length, view.data),
        (0, 1, 2, bytes.as_ptr().addr())
    );
    assert_eq!(view.stamp, buffer_relocations());
    view.retract();
    assert_eq!(view.detached, 1);
}
