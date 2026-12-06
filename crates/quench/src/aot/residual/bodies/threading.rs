//! The truthiness jumps threaded through their re-tests (`threaded`): a jump whose edge already decides the test it
//! lands on goes where that test would, and a jump past a read of a local or capture goes past a copy of the read.
use super::index::landed;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Traits, WideInstruction};
use quench_runtime::staged::Operation;

/// The instructions a threaded edge goes past where the read's test is not taken: the load and its test, which the
/// edge's copy of the load precedes.
const LOAD_AND_TEST_LEN: u32 = 2;

/// `code` with each truthiness jump threaded through a re-test it lands on: where the jump's register was just read
/// from a local or capture, and its target reads the same one again and tests that, the jump's edge already decides
/// the test. The edge goes to a copy of the read followed by a jump to the decided successor, appended past the code
/// (no instruction moves), so the analysis sees each path's own facts there rather than their join
/// (`while (f || i < n) { if (f) ... else a[i] }`: the `else` is reached only where `i < n` held).
pub(super) fn threaded(mut code: Vec<WideInstruction>) -> Vec<WideInstruction> {
    // Where control lands other than by falling through: a jump's register is its read only where none lands on it.
    let landed = landed(&code);
    decide_tested_jumps(&mut code);
    thread_reads(&mut code, &landed);
    code
}

/// Decides each truthiness jump that lands on a test of its own register: the edge decides that test, so the jump goes
/// where the test would.
fn decide_tested_jumps(code: &mut [WideInstruction]) {
    for pc in 0..code.len() {
        let jump = code[pc];
        if !is_truthiness_jump(jump) {
            continue;
        }
        let target = jump.jump_target() as usize;
        match code.get(target).copied() {
            Some(test) if is_truthiness_jump(test) && test.register_a() == jump.register_a() => {
                let decided = if jumps_on_true(jump) == jumps_on_true(test) {
                    test.jump_target()
                } else {
                    target as u32 + 1
                };
                code[pc] = WideInstruction::new(jump.op(), jump.a(), jump.b(), jump.c(), decided);
            }
            _ => {}
        }
    }
}

/// Threads each truthiness jump past a re-read of the local or capture it just read (`threaded`): its edge goes to a
/// copy of the read, appended past the code, followed by the decided successor.
fn thread_reads(code: &mut Vec<WideInstruction>, landed: &BitSet) {
    for pc in 1..code.len() {
        let (jump, before) = (code[pc], code[pc - 1]);
        if !is_truthiness_jump(jump)
            || landed.contains(pc)
            || read_of(before).is_none()
            || before.result_register() != jump.register_a()
        {
            continue;
        }
        let target = jump.jump_target() as usize;
        let (Some(load), Some(test)) = (code.get(target).copied(), code.get(target + 1).copied())
        else {
            continue;
        };
        if read_of(load) != read_of(before)
            || !is_truthiness_jump(test)
            || test.register_a() != load.result_register()
        {
            continue;
        }
        let taken = jumps_on_true(jump) == jumps_on_true(test);
        let decided = if taken {
            test.jump_target()
        } else {
            target as u32 + LOAD_AND_TEST_LEN
        };
        let copy = code.len() as u32;
        code.push(load);
        code.push(Operation::<u64, ()>::encode_jump(decided));
        code[pc] = WideInstruction::new(jump.op(), jump.a(), jump.b(), jump.c(), copy);
    }
}

/// The local or capture `instruction` reads, as (kind, depth, slot): a capture by its depth and slot, a frame local by
/// its window slot.
fn read_of(instruction: WideInstruction) -> Option<(u8, u16, u16)> {
    let traits = instruction.op().traits();
    if traits.has(Traits::CAPTURE_LOAD) {
        Some((0u8, instruction.capture_depth(), instruction.capture_slot()))
    } else if traits.has(Traits::FRAME_LOCAL_LOAD) {
        Some((1, 0, quench_runtime::staged::window_slot(instruction.imm())))
    } else {
        None
    }
}

/// Whether `instruction` is a jump on its register's truthiness (`Traits::TRUTHINESS_JUMP`).
fn is_truthiness_jump(instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::TRUTHINESS_JUMP)
}

/// Whether the truthiness `jump` is taken on a true register (`Traits::JUMPS_ON_TRUE`).
fn jumps_on_true(jump: WideInstruction) -> bool {
    jump.op().traits().has(Traits::JUMPS_ON_TRUE)
}
