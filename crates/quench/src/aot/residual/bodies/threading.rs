//! The truthiness jumps of a function's code, threaded through the tests they land on (`threaded`): a jump whose
//! edge decides the test it lands on goes where that test would, and a jump that re-reads the local or capture it tests
//! gets its own copy of the read, so the analysis reads each path's facts there rather than their join.

use super::index::landed;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Traits, WideInstruction};
use quench_runtime::staged::Operation;

/// The read of a local or capture: its kind (a capture's `0`, a frame local's `1`), its depth and its slot.
type ReadSource = (u8, u16, u16);
/// The instructions past a test's target that a threaded edge passes: the copy of the read, then the test.
const READ_AND_TEST: u32 = 2;

/// Whether `instruction` is a truthiness jump: one that tests its register's truth.
fn is_test(instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::TRUTHINESS_JUMP)
}

/// Whether the truthiness jump `instruction` is taken where its register is true.
fn jumps_on_true(instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::JUMPS_ON_TRUE)
}

/// The local or capture `instruction` reads, where it reads one.
fn read_source(instruction: WideInstruction) -> Option<ReadSource> {
    let traits = instruction.op().traits();
    if traits.has(Traits::CAPTURE_LOAD) {
        Some((0, instruction.capture_depth(), instruction.capture_slot()))
    } else if traits.has(Traits::FRAME_LOCAL_LOAD) {
        Some((1, 0, quench_runtime::staged::window_slot(instruction.imm())))
    } else {
        None
    }
}

/// `code` with each truthiness jump threaded: first through the test it lands on, then through the re-test of its read
/// (`decide_landed_tests`, `thread_reads`). The landings are those of the code as given.
pub(super) fn threaded(mut code: Vec<WideInstruction>) -> Vec<WideInstruction> {
    let landed = landed(&code);
    decide_landed_tests(&mut code);
    thread_reads(&mut code, &landed);
    code
}

/// Each truthiness jump that lands on a test of its own register goes where that test's edge decides: the test's own
/// target where both jumps test alike, else the instruction past the test.
fn decide_landed_tests(code: &mut [WideInstruction]) {
    for pc in 0..code.len() {
        let jump = code[pc];
        if !is_test(jump) {
            continue;
        }
        let target = jump.jump_target() as usize;
        let Some(test) = code.get(target).copied() else {
            continue;
        };
        if is_test(test) && test.register_a() == jump.register_a() {
            let decided = if jumps_on_true(jump) == jumps_on_true(test) {
                test.jump_target()
            } else {
                target as u32 + 1
            };
            code[pc] = WideInstruction::new(jump.op(), jump.a(), jump.b(), jump.c(), decided);
        }
    }
}

/// Each truthiness jump that re-tests the read it follows gets its own copy of that read, appended past the code, with
/// an edge to the successor its decided path takes (`retest_edge`); the jump then goes to that copy.
fn thread_reads(code: &mut Vec<WideInstruction>, landed: &BitSet) {
    for pc in 1..code.len() {
        if landed.contains(pc) {
            continue;
        }
        let Some((load, decided)) = retest_edge(code, pc) else {
            continue;
        };
        let jump = code[pc];
        let copy = code.len() as u32;
        code.push(load);
        code.push(Operation::<u64, ()>::encode_jump(decided));
        code[pc] = WideInstruction::new(jump.op(), jump.a(), jump.b(), jump.c(), copy);
    }
}

/// The copy of the read that the jump at `pc` re-tests, and the successor its edge decides: where the jump's register
/// was just read from a local or capture, and the jump's target reads the same one again and tests that. `None` where
/// the jump re-tests no read it follows.
fn retest_edge(code: &[WideInstruction], pc: usize) -> Option<(WideInstruction, u32)> {
    let (jump, before) = (code[pc], code[pc - 1]);
    if !is_test(jump)
        || read_source(before).is_none()
        || before.result_register() != jump.register_a()
    {
        return None;
    }
    let target = jump.jump_target() as usize;
    let (load, test) = (code.get(target).copied()?, code.get(target + 1).copied()?);
    if read_source(load) != read_source(before)
        || !is_test(test)
        || test.register_a() != load.result_register()
    {
        return None;
    }
    let decided = if jumps_on_true(jump) == jumps_on_true(test) {
        test.jump_target()
    } else {
        target as u32 + READ_AND_TEST
    };
    Some((load, decided))
}
