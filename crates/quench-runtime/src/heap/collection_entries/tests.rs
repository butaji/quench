use super::*;

fn filled(count: i32) -> CollectionEntries<Value> {
    let mut entries = CollectionEntries::default();
    for key in 0..count {
        entries.push(Value::integer(key), number_key_hash(f64::from(key)));
    }
    entries
}

#[test]
fn a_duplicate_keeps_the_live_entries_and_their_lookups_and_drops_iterators() {
    for count in [3, 40] {
        let mut original = filled(count);
        original.register_iterator(Value::integer(7));
        for key in (0..count).step_by(2) {
            let hash = number_key_hash(f64::from(key));
            let slot = original
                .position(Value::integer(key), hash, |_| false)
                .expect("the key is present");
            original.remove(slot);
        }
        let mut copy = original.duplicate();
        assert_eq!(copy.to_vec(), original.to_vec());
        assert_eq!(copy.len(), original.len());
        for key in 0..count {
            let found = copy.position(Value::integer(key), number_key_hash(f64::from(key)), |_| {
                false
            });
            assert_eq!(found.is_some(), key % 2 == 1, "key {key} of {count}");
        }
        assert!(
            copy.take_iterators().is_empty(),
            "a copy registers no iterator of the original"
        );
        copy.push(Value::integer(count), number_key_hash(f64::from(count)));
        assert_eq!(copy.len(), original.len() + 1);
    }
}
