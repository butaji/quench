use super::*;
use crate::heap::ArenaEntries;

fn key(n: i32) -> Value {
    Value::integer(n)
}

fn filled(arenas: &mut CollectionArenas, count: i32) -> ArenaEntries {
    let entries = (0..count).map(|key| (Value::integer(key), number_key_hash(f64::from(key))));
    EntriesViewMut::<Value>::from_hashed(arenas, entries)
}

/// Finds `n` by identity, with the hash `hash` gives it.
fn find(
    arenas: &CollectionArenas,
    entries: ArenaEntries,
    n: i32,
    hash: impl Fn(i32) -> u64,
) -> Option<usize> {
    EntriesView::<Value>::new(arenas, entries).position(key(n), hash(n), |_| false)
}

#[test]
fn a_duplicate_keeps_the_live_entries_and_their_lookups_and_drops_iterators() {
    for count in [3, 40] {
        let mut arenas = CollectionArenas::default();
        let mut original = filled(&mut arenas, count);
        arenas.register_iterator(&mut original, Value::integer(7));
        let mut view = EntriesViewMut::<Value>::new(&mut arenas, original);
        for key in (0..count).step_by(2) {
            let hash = number_key_hash(f64::from(key));
            let slot = view
                .view()
                .position(Value::integer(key), hash, |_| false)
                .expect("the key is present");
            view.remove(slot);
        }
        let copy = view.duplicate();
        original = view.into_entries();
        let original_len = EntriesView::<Value>::new(&arenas, original).len();
        {
            let copy_view = EntriesView::<Value>::new(&arenas, copy);
            let original_view = EntriesView::<Value>::new(&arenas, original);
            assert_eq!(copy_view.to_vec(), original_view.to_vec());
            assert_eq!(copy_view.len(), original_len);
            for key in 0..count {
                let hash = number_key_hash(f64::from(key));
                let found = copy_view.position(Value::integer(key), hash, |_| false);
                assert_eq!(found.is_some(), key % 2 == 1, "key {key} of {count}");
            }
        }
        let mut copy = copy;
        assert!(
            arenas.take_iterators(&mut copy).is_empty(),
            "a copy registers no iterator of the original"
        );
        let mut view = EntriesViewMut::<Value>::new(&mut arenas, copy);
        view.push(Value::integer(count), number_key_hash(f64::from(count)));
        assert_eq!(view.view().len(), original_len + 1);
    }
}

/// Removes every key that is not a multiple of three, each found again through `hash`.
fn remove_two_thirds_of_keys(
    arenas: &mut CollectionArenas,
    mut entries: ArenaEntries,
    hash: impl Fn(i32) -> u64 + Copy,
) -> ArenaEntries {
    let mut compacted = false;
    for n in (0..200).filter(|n| n % 3 != 0) {
        let slot = find(arenas, entries, n, hash).expect("a pushed key is found");
        let mut view = EntriesViewMut::<Value>::new(arenas, entries);
        compacted |= view.remove(slot).is_some();
        entries = view.into_entries();
        assert_eq!(find(arenas, entries, n, hash), None);
    }
    assert!(compacted);
    entries
}

#[test]
#[test]
fn index_finds_every_key_through_growth_deletes_and_compaction() {
    // A constant hash puts every key in one chain; a spread one exercises the buckets.
    for hash in [(|_| 7) as fn(i32) -> u64, |n| {
        (n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    }] {
        let mut arenas = CollectionArenas::default();
        let mut entries = ArenaEntries::default();
        for n in 0..200 {
            assert_eq!(find(&arenas, entries, n, hash), None);
            let mut view = EntriesViewMut::<Value>::new(&mut arenas, entries);
            view.push(key(n), hash(n));
            entries = view.into_entries();
            assert_eq!(find(&arenas, entries, n, hash), Some(n as usize));
        }
        entries = remove_two_thirds_of_keys(&mut arenas, entries, hash);
        for n in 0..200 {
            let found = find(&arenas, entries, n, hash)
                .map(|slot| EntriesView::<Value>::new(&arenas, entries).get(slot));
            assert_eq!(found, (n % 3 == 0).then_some(Some(key(n))));
        }
        let mut view = EntriesViewMut::<Value>::new(&mut arenas, entries);
        view.clear();
        entries = view.into_entries();
        assert_eq!(
            (
                EntriesView::<Value>::new(&arenas, entries).len(),
                find(&arenas, entries, 0, hash)
            ),
            (0, None)
        );
    }
}

#[test]
fn a_clear_during_a_walk_leaves_holes_the_index_skips() {
    let mut arenas = CollectionArenas::default();
    let mut view = EntriesViewMut::<Value>::new(&mut arenas, ArenaEntries::default());
    (0..20).for_each(|n| view.push(key(n), n as u64));
    let mut entries = view.into_entries();
    entries.begin_walk();
    let mut view = EntriesViewMut::<Value>::new(&mut arenas, entries);
    view.clear();
    assert_eq!(view.view().position(key(3), 3, |_| false), None);
    view.push(key(3), 3);
    assert_eq!(view.view().position(key(3), 3, |_| false), Some(20));
    let mut entries = view.into_entries();
    entries.end_walk();
}
