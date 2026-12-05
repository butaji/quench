//! Truthiness jumps threaded through the tests they land on: a jump onto a test of its own register is decided by its
//! edge, and a jump onto a re-read of the slot it read takes a copy of the read and goes on past the test it decides.
use super::index::landed;
use super::*;
use quench_runtime::bitset::BitSet;
use quench_runtime::staged::Operation;

/// The slot a read instruction loads: a capture (its depth and slot), or a frame local.
#[derive(PartialEq)]
enum SlotRead {
    Capture { depth: u16, slot: u16 },
    Frame { slot: u16 },
}

/// The slot `instruction` loads, where it reads a capture or a frame local.
fn slot_read(instruction: WideInstruction) -> Option<SlotRead> {
    let traits = instruction.op().traits();
    if traits.has(Traits::CAPTURE_LOAD) {
        Some(SlotRead::Capture {
            depth: instruction.capture_depth(),
            slot: instruction.capture_slot(),
        })
    } else if traits.has(Traits::FRAME_LOCAL_LOAD) {
        Some(SlotRead::Frame {
            slot: quench_runtime::staged::window_slot(instruction.imm()),
        })
    } else {
        None
    }
}

/// Whether `instruction` is a truthiness jump.
fn is_test(instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::TRUTHINESS_JUMP)
}

/// Whether `jump` is taken on a true register (`JUMPS_ON_TRUE`).
fn jumps_on_true(jump: WideInstruction) -> bool {
    jump.op().traits().has(Traits::JUMPS_ON_TRUE)
}

/// The instructions a re-read takes before the test it decides: its load and the test after it.
const READ_AND_TEST: u32 = 2;

/// Each truthiness jump whose target tests the same register is decided by its own edge: it jumps where that test
/// would go.
fn decide_jumps_to_tests(code: &mut [WideInstruction]) {
    for pc in 0..code.len() {
        let jump = code[pc];
        if !is_test(jump) {
            continue;
        }
        let target = jump.jump_target() as usize;
        let Some(test) = code.get(target).copied() else {
            continue;
        };
        if !is_test(test) || test.register_a() != jump.register_a() {
            continue;
        }
        let decided = if jumps_on_true(jump) == jumps_on_true(test) {
            test.jump_target()
        } else {
            target as u32 + 1
        };
        code[pc] = WideInstruction::new(jump.op(), jump.a(), jump.b(), jump.c(), decided);
    }
}

/// Each truthiness jump read just before from a slot, and landing on a re-read of that slot followed by a test of the
/// loaded register, goes to a copy of the read appended to `code` and a jump to the successor the edge decides. A jump
/// `landed` on is left alone.
fn thread_rereads(code: &mut Vec<WideInstruction>, landed: &BitSet) {
    for pc in 1..code.len() {
        let (jump, before) = (code[pc], code[pc - 1]);
        if !is_test(jump)
            || landed.contains(pc)
            || slot_read(before).is_none()
            || before.result_register() != jump.register_a()
        {
            continue;
        }
        let target = jump.jump_target() as usize;
        let (Some(load), Some(test)) = (code.get(target).copied(), code.get(target + 1).copied())
        else {
            continue;
        };
        if slot_read(load) != slot_read(before)
            || !is_test(test)
            || test.register_a() != load.result_register()
        {
            continue;
        }
        let decided = if jumps_on_true(jump) == jumps_on_true(test) {
            test.jump_target()
        } else {
            target as u32 + READ_AND_TEST
        };
        let copy = code.len() as u32;
        code.push(load);
        code.push(Operation::<u64, ()>::encode_jump(decided));
        code[pc] = WideInstruction::new(jump.op(), jump.a(), jump.b(), jump.c(), copy);
    }
}

/// `code` with each truthiness jump threaded through a re-test it lands on: where the jump's register was just read
/// from a local or capture, and its target reads the same one again and tests that, the jump's edge already decides
/// the test. The edge goes to a copy of the read followed by a jump to the decided successor, appended past the code
/// (no instruction moves), so the analysis sees each path's own facts there rather than their join
/// (`while (f || i < n) { if (f) ... else a[i] }`: the `else` is reached only where `i < n` held).
pub(super) fn threaded(mut code: Vec<WideInstruction>) -> Vec<WideInstruction> {
    // Taken before any jump moves: a jump's register is its read only where no edge lands on it.
    let landed = landed(&code);
    decide_jumps_to_tests(&mut code);
    thread_rereads(&mut code, &landed);
    code
}
