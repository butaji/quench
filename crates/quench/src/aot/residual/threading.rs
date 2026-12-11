//! Jump threading of a body before the solve (`bodies::body_of`): a truthiness jump whose edge already decides the
//! test it lands on goes where that test would, so the analysis sees each path's own facts rather than their join.
use super::bodies::{ProgramPc, landed};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Traits, WideInstruction};
use quench_runtime::staged::Operation;

/// The instructions a re-test is, which a decided edge passes: the re-read and its test.
const RETEST: u32 = 2;

/// `code` with each truthiness jump threaded through a re-test it lands on: where the jump's register was just read
/// from a local or capture, and its target reads the same one again and tests that, the jump's edge already decides
/// the test. The edge goes to a copy of the read followed by a jump to the decided successor, appended past the code
/// (no instruction moves), so the analysis sees each path's own facts there rather than their join
/// (`while (f || i < n) { if (f) ... else a[i] }`: the `else` is reached only where `i < n` held). Each copy takes the
/// site of the read it copies.
pub(super) fn threaded(
    mut code: Vec<WideInstruction>,
    sites: Vec<ProgramPc>,
) -> (Vec<WideInstruction>, Vec<ProgramPc>) {
    // Where control lands other than by falling through: a jump's register is its read only where none lands on it.
    let landed = landed(&code);
    decided_tests(&mut code);
    reread_copies(code, sites, &landed)
}

/// The local or capture `instruction` reads, where it reads one.
fn local_read(instruction: WideInstruction) -> Option<(bool, u16, u16)> {
    let traits = instruction.op().traits();
    if traits.has(Traits::CAPTURE_LOAD) {
        Some((
            false,
            instruction.capture_depth(),
            instruction.capture_slot(),
        ))
    } else if traits.has(Traits::FRAME_LOCAL_LOAD) {
        Some((
            true,
            0,
            quench_runtime::staged::window_slot(instruction.imm()),
        ))
    } else {
        None
    }
}

fn tests(instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::TRUTHINESS_JUMP)
}

fn truthy(jump: WideInstruction) -> bool {
    jump.op().traits().has(Traits::JUMPS_ON_TRUE)
}

/// `jump` taking the edge to `target`.
fn to(jump: WideInstruction, target: u32) -> WideInstruction {
    WideInstruction::new(jump.op(), jump.a(), jump.b(), jump.c(), target)
}

/// Each jump landing on a test of its own register: the edge decides the test, so it goes where the test would.
fn decided_tests(code: &mut [WideInstruction]) {
    for pc in 0..code.len() {
        let jump = code[pc];
        if !tests(jump) {
            continue;
        }
        let target = jump.jump_target() as usize;
        match code.get(target).copied() {
            Some(test) if tests(test) && test.register_a() == jump.register_a() => {
                let decided = if truthy(jump) == truthy(test) {
                    test.jump_target()
                } else {
                    target as u32 + 1
                };
                code[pc] = to(jump, decided);
            }
            _ => {}
        }
    }
}

/// Each jump that tests a read and lands on a re-read and test of it, sent to a copy of the read and a jump to the
/// successor its edge decides, both past the code at the site of the read.
fn reread_copies(
    mut code: Vec<WideInstruction>,
    mut sites: Vec<ProgramPc>,
    landed: &BitSet,
) -> (Vec<WideInstruction>, Vec<ProgramPc>) {
    for pc in 1..code.len() {
        let (jump, before) = (code[pc], code[pc - 1]);
        if !tests(jump)
            || landed.contains(pc)
            || local_read(before).is_none()
            || before.result_register() != jump.register_a()
        {
            continue;
        }
        let target = jump.jump_target() as usize;
        let (Some(load), Some(test)) = (code.get(target).copied(), code.get(target + 1).copied())
        else {
            continue;
        };
        if local_read(load) != local_read(before)
            || !tests(test)
            || test.register_a() != load.result_register()
        {
            continue;
        }
        let decided = if truthy(jump) == truthy(test) {
            test.jump_target()
        } else {
            target as u32 + RETEST
        };
        code[pc] = to(jump, code.len() as u32);
        code.extend([load, Operation::<u64, ()>::encode_jump(decided)]);
        sites.extend([sites[target], sites[target]]);
    }
    (code, sites)
}
