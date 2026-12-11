use super::*;

/// A few members of `word`: its ends and words with its unknown bits set by a seed.
fn members(word: AbstractWord, seed: u64) -> Vec<u64> {
    let mut found = vec![];
    for candidate in [word.low, word.high, word.value, word.value | word.mask] {
        if word.contains(candidate) {
            found.push(candidate);
        }
    }
    let mut state = seed | 1;
    for _ in 0..64 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let candidate = word.value | (state & word.mask);
        if word.contains(candidate) {
            found.push(candidate);
        }
    }
    found
}

fn samples() -> Vec<AbstractWord> {
    vec![
        AbstractWord::constant(0),
        AbstractWord::constant(7),
        AbstractWord::constant(u64::MAX),
        AbstractWord::width(8),
        AbstractWord::width(32),
        AbstractWord::interval(3, 900),
        AbstractWord::interval(u64::MAX - 5, u64::MAX),
        AbstractWord::bits(0xfff9_0000_0000_0000, 0xffff_ffff),
        AbstractWord::bits(0x10, 0x0f),
        AbstractWord::TOP,
    ]
}

/// Every operation's result holds the concrete result of every sampled pair of members.
#[test]
fn transfers_hold_every_concrete_result() {
    type Pair = (
        fn(AbstractWord, AbstractWord) -> AbstractWord,
        fn(u64, u64) -> u64,
    );
    let operations: [Pair; 7] = [
        (AbstractWord::add, u64::wrapping_add),
        (AbstractWord::sub, u64::wrapping_sub),
        (AbstractWord::mul, u64::wrapping_mul),
        (AbstractWord::and, |a, b| a & b),
        (AbstractWord::or, |a, b| a | b),
        (AbstractWord::xor, |a, b| a ^ b),
        (
            |a, b| a.shr(b.and(AbstractWord::constant(63))),
            |a, b| a >> (b & 63),
        ),
    ];
    for (index, &(abstract_, concrete)) in operations.iter().enumerate() {
        for (i, &a) in samples().iter().enumerate() {
            for (j, &b) in samples().iter().enumerate() {
                let result = abstract_(a, b);
                for x in members(a, i as u64 * 31 + 1) {
                    for y in members(b, j as u64 * 17 + 3) {
                        let z = concrete(x, y);
                        assert!(
                            result.contains(z),
                            "op {index}: {a:?} {b:?} -> {result:?} misses {z:#x} of {x:#x} {y:#x}"
                        );
                    }
                }
            }
        }
    }
}

/// A known condition is the concrete outcome of every sampled pair, and join holds both sides.
#[test]
fn conditions_and_joins_hold_their_members() {
    for (i, &a) in samples().iter().enumerate() {
        for (j, &b) in samples().iter().enumerate() {
            let joined = a.join(b);
            for x in members(a, i as u64 + 5)
                .into_iter()
                .chain(members(b, j as u64 + 9))
            {
                assert!(joined.contains(x));
            }
            for x in members(a, i as u64 + 11) {
                for y in members(b, j as u64 + 13) {
                    if let Some(known) = a.ult(b).known() {
                        assert_eq!(known, x < y);
                    }
                    if let Some(known) = a.eq(b).known() {
                        assert_eq!(known, x == y);
                    }
                }
            }
            for x in members(a, i as u64 + 2) {
                assert!(a.low32().contains(x & 0xffff_ffff));
                assert!(
                    a.sar32(3)
                        .contains(u64::from(((x as u32 as i32) >> 3) as u32))
                );
                assert!(a.shl(4).contains(x << 4));
            }
        }
    }
}

/// A tag test of a word whose tag bits are known decides: the facts a row derives are exact where
/// the bits are.
#[test]
fn known_tag_bits_decide_tag_tests() {
    let int32 = AbstractWord::bits(0xfff9_0000_0000_0000, u64::from(u32::MAX));
    let tag = int32.shr(AbstractWord::constant(48));
    assert_eq!(tag.eq(AbstractWord::constant(0xfff9)), AbstractCond::True);
    assert_eq!(tag.eq(AbstractWord::constant(0xfffa)), AbstractCond::False);
    assert_eq!(
        int32.ult(AbstractWord::constant(0xfff8_0000_0000_0000)),
        AbstractCond::False
    );
    let byte = AbstractWord::width(8);
    assert_eq!(byte.ult(AbstractWord::constant(256)), AbstractCond::True);
    assert_eq!(byte.add(AbstractWord::constant(1)).high(), 256);
}
