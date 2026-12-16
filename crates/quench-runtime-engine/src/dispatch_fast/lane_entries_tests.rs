//! Compare entry bits with independent bounded walks from every candidate.
use super::*;
use quench_runtime::bytecode::Op;

fn admits(
    code: &[WideInstruction],
    exits: &BitSet,
    mut pc: usize,
    cap: usize,
    jumps: bool,
) -> bool {
    for _ in 0..cap {
        let Some(inst) = code.get(pc) else {
            return false;
        };
        if inst.op() == Op::Await {
            return true;
        }
        if exits.contains(pc) {
            return false;
        }
        pc = if jumps && inst.op() == Op::Jump {
            inst.imm() as usize
        } else {
            pc + 1
        };
    }
    true
}

#[test]
fn entry_bits_follow_only_the_requested_prefix() {
    let mut seed = 17u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 8
    };
    for len in [0, 1, 2, 3, 8, 63, 64, 65, 129] {
        for _ in 0..64 {
            let code: Vec<_> = (0..len)
                .map(|_| {
                    let op = match next() % 8 {
                        0 => Op::Await,
                        1..=3 => Op::Jump,
                        _ => Op::Move,
                    };
                    WideInstruction::new(op, 0, 0, 0, next() % (len as u32 + 1))
                })
                .collect();
            let exits = BitSet::from_fn(len, |_| next() % 4 == 0);
            let acc: Vec<_> = (0..len)
                .map(|_| if next() % 4 == 0 { 1 } else { NO_ACCUMULATOR })
                .collect();
            for jumps in [false, true] {
                for cap in [1, LANE_ENTRY_MIN_RUN, LANE_ENTRY_MIN_CALL_RUN] {
                    check_entries(&code, &exits, &acc, cap, jumps);
                }
            }
        }
    }
}

fn check_entries(code: &[WideInstruction], exits: &BitSet, acc: &[u16], cap: usize, jumps: bool) {
    let bits = lane_entries(code, exits, acc, cap, jumps);
    for (pc, &register) in acc.iter().enumerate() {
        let expected = register == NO_ACCUMULATOR && admits(code, exits, pc, cap, jumps);
        assert_eq!(bits[pc / 64] >> (pc % 64) & 1 != 0, expected);
    }
    let closed = code.iter().enumerate().any(|(pc, inst)| {
        inst.op() == Op::Jump
            && inst.imm() as usize <= pc
            && !(inst.imm() as usize..=pc).any(|i| exits.contains(i))
    });
    assert_eq!(closes_loop(code, exits), closed);
}
