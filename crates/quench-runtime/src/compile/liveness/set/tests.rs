use super::RegisterSet;

#[test]
fn a_set_spans_eight_words_and_shifts_within_them() {
    assert_eq!(RegisterSet::BITS, 512);
    for register in [0, 63, 64, 127, 128, 255, 256, 511] {
        let set = RegisterSet::bit(register);
        assert!(set.contains(register));
        assert!(!set.contains(register + 1));
    }
    assert_eq!(
        RegisterSet::bit(200)
            .checked_shl(400)
            .map(|set| set.contains(600)),
        None
    );
    assert!(
        RegisterSet::bit(8)
            .checked_shl(300)
            .is_some_and(|set| set.contains(308))
    );
    assert!((RegisterSet::MAX >> 4).contains(507));
    assert_eq!(
        u64::try_from(RegisterSet::bit(63)).map(|word| word.count_ones()),
        Ok(1)
    );
    assert!(u64::try_from(RegisterSet::bit(64)).is_err());
    assert_eq!(RegisterSet::from(u128::MAX).as_u128(), Some(u128::MAX));
    assert_eq!(RegisterSet::bit(255).as_u128(), None);
}
