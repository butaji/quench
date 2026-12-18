use super::*;
use super::site_table::SiteEntry;

#[test]
fn own_and_inherited_shapes_survive_site_storage() {
    let shape = ShapeId::from_raw(17);
    let own = FieldCache::own(shape, SlotIndex::from_word(u32::from(u16::MAX)));
    let loaded = FieldCache::load(own.store());
    assert_eq!(loaded.receiver_shape(), shape);
    assert_eq!(loaded.holder_shape(), None);
    assert_eq!(loaded.staged_slot(), u16::MAX);

    let inherited = FieldCache { holder: 0, holder_id: 23, ..own };
    let loaded = FieldCache::load(inherited.store());
    assert_eq!(loaded.holder_shape(), Some(ShapeId::from_raw(0)));
    assert_eq!(loaded.holder_id, 23);
}

#[test]
fn formed_hint_preserves_the_whole_layout_id() {
    let layout = LayoutId::from_raw(91);
    let hint = FieldCache { receiver: layout.raw(), ..EMPTY_CACHE };
    assert_eq!(FieldCache::load(hint.store()).receiver_layout(), layout);
}
