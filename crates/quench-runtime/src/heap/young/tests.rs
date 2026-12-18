use super::*;

#[test]
fn fates_split_young_slots_by_mark_and_age() {
    let (young, marked, aged) = (0b1111_1100, 0b0101_0101, 0b0001_0100);
    let first = Fates::of(young, marked, aged & young, false);
    assert_eq!(
        (first.dead, first.stays, first.promoted),
        (0b1010_1000, 0, 0b0101_0100)
    );
    let second = Fates::of(young, marked, aged & young, true);
    assert_eq!(
        (second.dead, second.stays, second.promoted),
        (0b1010_1000, 0b0100_0000, 0b0001_0100)
    );
    assert_eq!((second.aged_marked, second.aged_dead), (0b0001_0100, 0));
}

#[test]
fn sweep_frees_dead_ages_first_survivors_and_promotes_aged_ones() {
    let marks = [AtomicU64::new(0b0110), AtomicU64::new(1)];
    let mut young = YoungSlots::default();
    [1, 2, 3, 5, 64, 65]
        .into_iter()
        .for_each(|index| young.insert(index));
    let (mut aged, mut promoted, mut freed) = (vec![0b0100], Vec::new(), Vec::new());
    let sweep = young.sweep(
        &marks,
        &mut aged,
        PromotionAge::Second,
        &mut promoted,
        |index| index != 3,
        |word, bits| freed.push((word, bits)),
    );
    assert_eq!(freed, vec![(0, 0b10_0000), (1, 0b10)]);
    assert_eq!(promoted, vec![Value::heap(2)]);
    assert_eq!((sweep.swept, sweep.promoted, sweep.stays_young), (6, 1, 2));
    assert_eq!(young.indices().collect::<Vec<_>>(), vec![1, 64]);
    assert_eq!(aged, vec![0b0010, 0b1]);
    assert_eq!(
        (
            marks[0].load(Ordering::Relaxed),
            marks[1].load(Ordering::Relaxed)
        ),
        (0b0100, 0)
    );
    assert_eq!((sweep.aged_fates.promoted, sweep.aged_fates.died), (1, 0));
}
