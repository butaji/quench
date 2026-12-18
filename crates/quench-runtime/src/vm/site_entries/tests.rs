use super::*;

#[test]
fn replacements_move_to_the_end_and_lookup_prefers_the_proved_link() {
    let mut set = FieldAddCacheSet::EMPTY;
    let atom = Atom::from_raw(7);
    let shape = ShapeId::from_raw(3);
    let entry = |chain| FieldAddCache {
        source_shape: shape,
        atom,
        chain,
        prototype_depth: 1,
        proved: Some(ProtoLink::from_bits(chain)),
        ..FieldAddCache::EMPTY
    };
    let lookup = |set: &FieldAddCacheSet, link| {
        set.find_for(shape, atom, ProtoLink::from_bits(link)).map(|(cache, proved)| (cache.chain, proved))
    };
    assert_eq!(lookup(&set, 1), None);
    set.insert(entry(1));
    set.insert(entry(1));
    assert!(set.rest.is_none());
    for chain in 2..=4 {
        set.insert(entry(chain));
    }
    set.insert(entry(2));
    assert_eq!(lookup(&set, 2), Some((2, true)));
    assert_eq!(lookup(&set, 5), Some((1, false)));
    set.insert(entry(5));
    assert_eq!(set.entries().map(|e| e.chain).collect::<Vec<_>>(), [3, 4, 2, 5]);
    assert_eq!(lookup(&set, 1), Some((3, false)));
    assert!(set.find(shape, Atom::from_raw(8)).is_none());
}
