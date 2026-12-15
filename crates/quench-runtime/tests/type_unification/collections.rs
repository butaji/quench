//! Dense/flat container and typed bitset unification tests.

use std::mem::size_of;

use quench_runtime::bitset::{BitSet, TypedBitSet};
use quench_runtime::bytecode::{Atom, Register};
use quench_runtime::dense_map::{DenseMap, FlatMap, FlatSet};

use super::{OTHER_WORD, SAMPLE_SHAPE};

#[test]
fn dense_map_supports_typed_keys() {
    assert_eq!(size_of::<DenseMap<u32, Atom>>(), size_of::<DenseMap<u32>>());
    const FIRST_ATOM: u32 = 2;
    const SECOND_ATOM: u32 = 5;
    const THIRD_ATOM: u32 = 8;
    const VALUE_A: u32 = 10;
    const VALUE_B: u32 = 20;
    const VALUE_C: u32 = 30;
    const VALUE_B_UPDATED: u32 = 25;

    let first = Atom::from_raw(FIRST_ATOM);
    let second = Atom::from_raw(SECOND_ATOM);
    let third = Atom::from_raw(THIRD_ATOM);
    let mut map: DenseMap<u32, Atom> = [
        (third, VALUE_C),
        (first, VALUE_A),
        (second, VALUE_B),
    ]
    .into_iter()
    .collect();

    assert_eq!(map.insert(second, VALUE_B_UPDATED), Some(VALUE_B));
    assert_eq!(map.get(&first), Some(&VALUE_A));
    assert!(map.contains_key(&second));
    if let Some(slot) = map.get_mut(&third) {
        *slot += VALUE_A;
    }
    assert_eq!(map.remove(&first), Some(VALUE_A));
    map.retain(|atom, _| atom == second);
    assert_eq!(
        map.into_iter().collect::<Vec<_>>(),
        vec![(second, VALUE_B_UPDATED)]
    );

    let reg = Register::from_raw(FIRST_ATOM as u16);
    let mut reg_map: DenseMap<u16, Register> = DenseMap::default();
    reg_map.insert(reg, OTHER_WORD as u16);
    assert_eq!(reg_map.get(&reg), Some(&(OTHER_WORD as u16)));

    let mut shape_map: DenseMap<u8, quench_edge::ShapeId> = DenseMap::default();
    shape_map.insert(SAMPLE_SHAPE, THIRD_ATOM as u8);
    assert_eq!(shape_map.get(&SAMPLE_SHAPE), Some(&(THIRD_ATOM as u8)));
}

#[test]
fn typed_bitset_preserves_key_identity_and_zero_overhead() {
    assert_eq!(size_of::<TypedBitSet<Register>>(), size_of::<BitSet>());
    const REG_LOW: u16 = 1;
    const REG_MID: u16 = 4;
    const REG_HIGH: u16 = 130;

    let low = Register::from_raw(REG_LOW);
    let mid = Register::from_raw(REG_MID);
    let high = Register::from_raw(REG_HIGH);
    let mut left = TypedBitSet::<Register>::new(usize::from(REG_MID) + 1);
    let mut right = TypedBitSet::<Register>::EMPTY;

    assert!(left.insert(low));
    assert!(left.insert_growing(high));
    assert!(right.insert_growing(mid));
    assert!(right.insert_growing(high));
    assert!(left.intersect_with(&right));
    assert_eq!(left.iter().collect::<Vec<_>>(), vec![high]);
    assert!(left.union_with(&right));
    assert_eq!(left.pop_first(), Some(mid));
    left.remove(high);
    assert!(left.is_empty());

    let mut atoms = TypedBitSet::<Atom>::EMPTY;
    let atom = Atom::from_raw(u32::from(REG_HIGH));
    atoms.insert_growing(atom);
    assert!(atoms.contains(atom));
    assert_eq!(atoms.iter().collect::<Vec<_>>(), vec![atom]);
}

#[test]
fn flat_map_keeps_first_entry_and_sorted_order() {
    const ATOM_LOW: u32 = 3;
    const ATOM_HIGH: u32 = 9;
    const ATOM_EXTRA: u32 = 6;
    const FIRST_SLOT: usize = 1;
    const SECOND_SLOT: usize = 7;
    const OTHER_SLOT: usize = 4;
    const OVERWRITE_SLOT: usize = 11;

    let low = Atom::from_raw(ATOM_LOW);
    let high = Atom::from_raw(ATOM_HIGH);
    let extra = Atom::from_raw(ATOM_EXTRA);
    let mut map = FlatMap::from_unsorted_keep_first([
        (high, OTHER_SLOT),
        (low, FIRST_SLOT),
        (low, SECOND_SLOT),
    ]);

    assert_eq!(map.get(&low), Some(&FIRST_SLOT));
    assert_eq!(map.insert(extra, OTHER_SLOT), None);
    assert_eq!(map.insert(low, OVERWRITE_SLOT), Some(FIRST_SLOT));
    if let Some(slot) = map.get_mut(&extra) {
        *slot = SECOND_SLOT;
    }
    assert_eq!(
        map.iter().map(|(&k, &v)| (k, v)).collect::<Vec<_>>(),
        vec![
            (low, OVERWRITE_SLOT),
            (extra, SECOND_SLOT),
            (high, OTHER_SLOT)
        ],
    );
    assert_eq!(map.remove(&extra), Some(SECOND_SLOT));
    assert!(!map.contains_key(&extra));
}

#[test]
fn flat_map_values_and_get_or_default() {
    const KEY_A: u32 = 2;
    const KEY_B: u32 = 5;
    const INITIAL_B: usize = 10;

    let mut map = FlatMap::new();
    let slot_b = map.get_or_default(KEY_B);
    *slot_b = INITIAL_B;
    assert_eq!(map.get_or_default(KEY_A), &0);
    assert_eq!(
        map.values().copied().collect::<Vec<_>>(),
        vec![0, INITIAL_B]
    );
    for (_, value) in map.iter_mut() {
        *value += 1;
    }
    for value in map.values_mut() {
        *value += 1;
    }
    assert_eq!(map.keys().copied().collect::<Vec<_>>(), vec![KEY_A, KEY_B]);
    assert_eq!(
        map.into_values().collect::<Vec<_>>(),
        vec![2, INITIAL_B + 2],
    );
}

#[test]
fn flat_map_from_iter_index_and_into_iter() {
    const EXTRA_CAPACITY: usize = 4;

    let mut map: FlatMap<u32, &'static str> = [(3, "a"), (1, "x"), (3, "b")].into_iter().collect();
    assert_eq!(map[&1], "x");
    assert_eq!(map[&3], "b");
    assert!(map.try_reserve(EXTRA_CAPACITY).is_ok());
    assert_eq!(map.into_iter().collect::<Vec<_>>(), vec![(1, "x"), (3, "b")]);
}

#[test]
fn flat_map_snap_round_trip() {
    use quench_runtime::snapshot::{Reader, Snap, Writer};

    const FIRST_KEY: u64 = 7;
    const SECOND_KEY: u64 = 3;

    let mut map: FlatMap<u64, Vec<u32>> = FlatMap::new();
    map.insert(FIRST_KEY, vec![10, 20]);
    map.insert(SECOND_KEY, vec![30]);

    let mut writer = Writer::new();
    map.snap(&mut writer).unwrap();
    let bytes = writer.finish();
    let mut reader = Reader::new(&bytes, None).unwrap();
    let restored: FlatMap<u64, Vec<u32>> = Snap::unsnap(&mut reader).unwrap();
    assert_eq!(restored, map);
}

#[test]
fn flat_set_operations_and_sorted_order() {
    let mut set = FlatSet::from([5_u32, 1, 5, 3]);
    assert_eq!(set.len(), 3);
    assert!(set.contains(&3));
    assert!(!set.insert(3));
    assert!(set.insert(2));
    assert!(set.remove(&1));
    assert!(!set.remove(&9));
    set.extend([4, 0, 2]);
    assert_eq!(set.pop_first(), Some(0));
    assert_eq!(set.pop_last(), Some(5));
    assert_eq!(set.iter().copied().collect::<Vec<_>>(), vec![2, 3, 4]);
    let collected: FlatSet<u32> = [4, 2].into_iter().collect();
    assert!(collected.is_subset(&set));
    assert!(!set.is_subset(&collected));
    assert_eq!(collected.into_iter().collect::<Vec<_>>(), vec![2, 4]);
}

#[test]
fn flat_map_retain_preserves_order_and_drops_unmatched() {
    const FIRST_KEY: u32 = 1;
    const SECOND_KEY: u32 = 2;
    const THIRD_KEY: u32 = 3;
    const INITIAL_VALUE: u32 = 10;
    const VALUE_STEP: u32 = 5;
    let mut map = FlatMap::from_unsorted_keep_first([
        (THIRD_KEY, INITIAL_VALUE),
        (FIRST_KEY, INITIAL_VALUE),
        (SECOND_KEY, INITIAL_VALUE),
    ]);
    map.retain(|&key, value| {
        *value += key * VALUE_STEP;
        key != SECOND_KEY
    });
    assert_eq!(
        map.iter().map(|(&k, &v)| (k, v)).collect::<Vec<_>>(),
        vec![
            (FIRST_KEY, INITIAL_VALUE + VALUE_STEP),
            (THIRD_KEY, INITIAL_VALUE + THIRD_KEY * VALUE_STEP),
        ]
    );
}
