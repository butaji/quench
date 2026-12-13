use super::*;

#[test]
fn union_keeps_the_first_root() {
    let mut sets = DefSets::new(4);
    assert_eq!(sets.union(2, 3), Some((2, 3)));
    assert_eq!(sets.union(1, 3), Some((1, 2)));
    assert_eq!(sets.find(3), 1);
    assert_eq!(sets.union(3, 2), None);
    assert_eq!(sets.join_all([0, 1]), Some(0));
    assert_eq!(sets.root(3), 0);
}

/// Two definitions of one register, at rows 1 and 2 of a loop 0 -> 1 -> 2 -> 0 that leaves
/// from row 2 to PC 10; the entry is bit 0.
#[test]
fn a_loop_reaches_its_header_with_both_definitions() {
    let successors = |row: usize, next: &mut dyn FnMut(Next)| match row {
        0 => next(Next::Row(1)),
        1 => next(Next::Row(2)),
        _ => {
            next(Next::Row(0));
            next(Next::Leave(10));
        }
    };
    let transfer = |row: usize, state: &mut [u64]| {
        if row > 0 {
            state[0] = 1 << row
        }
    };
    let flow = solve(4, 3, &[1], &transfer, &successors, false);
    assert_eq!(flow.row(0), &[0b101]);
    assert_eq!(flow.row(1), &[0b101]);
    assert_eq!(flow.row(2), &[0b010]);
    assert_eq!(
        (flow.leaf_pcs.as_slice(), flow.leaves.row(0)),
        (&[10][..], &[0b100][..])
    );
    assert_eq!(flow.reached, BitSet::from_fn(4, |row| row < 3));
    let reseeded = solve(4, 3, &[1], &transfer, &successors, true);
    assert_eq!(reseeded.row(3), &[1]);
    assert!(!reseeded.reached.contains(3));
    // Row 3's own definition (bit 3) reaches row 0 through its edge.
    assert_eq!(members(reseeded.row(0)).collect::<Vec<_>>(), [0, 2, 3]);
}
