//! Combine adjacent operations into single dispatches after all jumps are patched.
//! Each replacement has the same register effects in the same order. No branch can
//! enter a replacement in the middle, and a source line remains a stepping boundary.

use crate::op::{Ins, Op};
use crate::proto::Proto;
use crate::vm::code::jumps;

fn op(i: Ins) -> Op {
    Op::from_u8(i.code()).expect("builder emitted a known opcode")
}

fn target(pc: usize, i: Ins) -> usize {
    (pc + 1).wrapping_add_signed(i.sd())
}

fn pair(x: Ins, y: Ins) -> Option<Ins> {
    use Op::*;
    let a = x.a() as u8;
    let b = x.b() as u16;
    let c = y.b() as u16;
    let make = |kind| Ins::new(kind, a, b, c, 0);
    match (op(x), op(y)) {
        (Move, call @ (Call | TailCall)) if y.b() >= 2 && x.a() == y.a() + y.b() - 1 => Some(Ins::new(
            if call == Call { MoveCall } else { MoveTail },
            y.a() as u8,
            c,
            y.c() as u16,
            b,
        )),
        (Closure, SetGlobal) if x.a() == y.a() => Some(Ins::new(ClosureGlobal, a, b, c, y.d() as u16)),
        (LoadI, Return1) if x.a() == y.a() => Some(make(ReturnI)),
        (LoadK, Return1) if x.a() == y.a() => Some(make(ReturnK)),
        (LoadNil, Return1) if x.a() == y.a() && b == 0 => Some(make(ReturnNil)),
        (LoadBool, Return1) if x.a() == y.a() && x.c() == 0 => Some(make(ReturnBool)),
        (first, second) if x.a() + 1 == y.a() => loads(first, second).map(|kind| Ins::new(kind, a, b, c, y.c() as u16)),
        _ => None,
    }
}

fn loads(first: Op, second: Op) -> Option<Op> {
    use Op::*;
    Some(match (first, second) {
        (Move, Move) => Move2,
        (Move, LoadK) => MoveK,
        (Move, LoadI) => MoveI,
        (LoadK, Move) => KMove,
        (LoadI, Move) => IMove,
        (LoadI, LoadI) => I2,
        (LoadK, LoadI) => KI,
        (LoadI, LoadK) => IK,
        (GetGlobal, Move) => GlobalMove,
        (GetKernel, Move) => KernelMove,
        (GetGlobal, LoadI) => GlobalI,
        (GetGlobal, GetUpval) => GlobalUp,
        (GetGlobal, GetIndexI) => GlobalIndexI,
        (GetGlobal, GetIndex) => GlobalIndex,
        _ => return None,
    })
}

fn unary(load: Ins, call: Ins) -> Option<Ins> {
    let kernel = match op(load) {
        Op::GlobalMove => false,
        Op::KernelMove => true,
        _ => return None,
    };
    if call.a() != load.a() || call.b() != 2 {
        return None;
    }
    let kind = match (op(call), kernel) {
        (Op::Call, false) if call.c() == 2 => Op::GlobalCall1,
        (Op::TailCall, false) => Op::GlobalTail1,
        (Op::Call, true) if call.c() == 2 => Op::KernelCall1,
        (Op::TailCall, true) => Op::KernelTail1,
        _ => return None,
    };
    Some(Ins::new(kind, load.a() as u8, load.b() as u16, load.c() as u16, 0))
}

pub(super) fn compact(p: &mut Proto) {
    let n = p.code.len();
    let mut boundary = vec![false; n + 1];
    for (pc, &i) in p.code.iter().enumerate() {
        if jumps(op(i)) {
            boundary[target(pc, i)] = true;
        }
    }
    let mut positions = vec![0; n + 1];
    let (mut at, mut out) = (0, 0);
    while at < n {
        let joins = |i: usize| i < n && !boundary[i] && p.lines[i] == p.lines[at];
        let mut ins = p.code[at];
        let mut end = at + 1;
        if joins(end)
            && let Some(load) = pair(ins, p.code[end])
        {
            ins = load;
            end += 1;
            if joins(end)
                && let Some(call) = unary(load, p.code[end])
            {
                ins = call;
                end += 1;
            }
        }
        positions[at..end].fill(out);
        p.code[out] = ins;
        p.lines[out] = p.lines[at];
        at = end;
        out += 1;
    }
    positions[n] = out;
    p.code.truncate(out);
    p.lines.truncate(out);
    relocate(p, &positions);
}

fn relocate(p: &mut Proto, positions: &[usize]) {
    for (old, &new) in positions[..positions.len() - 1].iter().enumerate() {
        let i = p.code[new];
        if jumps(op(i)) {
            let offset = positions[target(old, i)] as isize - new as isize - 1;
            p.code[new] = Ins::new(op(i), i.a() as u8, i.b() as u16, i.c() as u16, offset as u16);
        }
    }
    for note in &mut p.notes {
        note.pc = positions[note.pc as usize] as u32;
    }
}

#[cfg(test)]
mod tests;
