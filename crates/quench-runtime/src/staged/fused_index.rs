//! The fused tables indexed by opcode: for each opcode, the `FUSED_ROWS` pairs and `FUSED_CHAINS` chains whose link at
//! a position is that opcode's row, one bit per table entry. An install pass intersects its records' masks and tests
//! only the entries left, so each record costs a constant number of row tests (`dispatch_fast::fuse_rows`).

use super::*;

/// Each opcode's `FUSED_ROWS` pairs whose link `link` (0 for `A`, 1 for `B`) is its row: bit `i` names pair `i`.
const fn pair_masks(link: usize) -> [u128; Op::COUNT] {
    let mut masks = [0u128; Op::COUNT];
    let mut pair = 0;
    while pair < FUSED_ROWS.len() {
        let (a, b, _) = FUSED_ROWS[pair];
        let op = if link == 0 { a } else { b };
        masks[op as usize] |= 1 << pair;
        pair += 1;
    }
    masks
}

/// Each opcode's `FUSED_CHAINS` chains whose link `link` is its row: bit `i` names chain `i`.
const fn chain_masks(link: usize) -> [u64; Op::COUNT] {
    let mut masks = [0u64; Op::COUNT];
    let mut chain = 0;
    while chain < FUSED_CHAINS.len() {
        masks[FUSED_CHAINS[chain][link] as usize] |= 1 << chain;
        chain += 1;
    }
    masks
}

/// The `FUSED_ROWS` pairs whose `A` is each opcode's row.
pub const PAIRS_BY_FIRST: [u128; Op::COUNT] = pair_masks(0);
/// The `FUSED_ROWS` pairs whose `B` is each opcode's row.
pub const PAIRS_BY_SECOND: [u128; Op::COUNT] = pair_masks(1);
/// The links every chain has (`FUSED_CHAINS` pads only its fourth): the links `CHAINS_BY_LINK` indexes.
pub const CHAIN_FIXED_LINKS: usize = CHAIN_LINKS - 1;
/// The `FUSED_CHAINS` chains whose link `k` is each opcode's row, for each fixed link `k`.
pub const CHAINS_BY_LINK: [[u64; Op::COUNT]; CHAIN_FIXED_LINKS] =
    [chain_masks(0), chain_masks(1), chain_masks(2)];

const _: () = assert!(
    FUSED_ROWS.len() <= u128::BITS as usize && FUSED_CHAINS.len() <= u64::BITS as usize,
    "a fused table outgrows its opcode masks"
);

/// The pairs that may fuse at the opcodes `a` then `b`, in table order.
pub const fn pair_candidates(a: Op, b: Op) -> u128 {
    PAIRS_BY_FIRST[a as usize] & PAIRS_BY_SECOND[b as usize]
}

/// The chains that may start at the opcodes `ops` (one per fixed link), in table order.
pub const fn chain_candidates(ops: [Op; CHAIN_FIXED_LINKS]) -> u64 {
    let mut candidates = u64::MAX;
    let mut link = 0;
    while link < CHAIN_FIXED_LINKS {
        candidates &= CHAINS_BY_LINK[link][ops[link] as usize];
        link += 1;
    }
    candidates
}
