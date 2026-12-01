//! Compiled-tier regressions, by domain.

use super::*;

#[path = "compiled_tests/entries.rs"]
mod entries;
#[path = "compiled_tests/isa_lowering.rs"]
mod isa_lowering;
#[path = "compiled_tests/loop_carried.rs"]
mod loop_carried;
#[path = "compiled_tests/loop_induction.rs"]
mod loop_induction;
#[path = "compiled_tests/native_arithmetic.rs"]
mod native_arithmetic;
#[path = "compiled_tests/slots.rs"]
mod slots;

/// The parameter `value` at the width `ty`: a 64-bit parameter passes through, a narrower one is reduced.
fn at_width(builder: &mut FunctionBuilder<'_>, ty: ir::Type, value: ir::Value) -> ir::Value {
    if ty == types::I64 {
        value
    } else {
        builder.ins().ireduce(ty, value)
    }
}

#[cfg(target_arch = "aarch64")]
mod branch_encoding {
    // A64 direct branch encodings; this fixture has no calls, jump tables
    // or literal islands. Compare the metadata with actual branch targets.
    pub(super) const B_MASK: u32 = 0xfc00_0000;
    pub(super) const B: u32 = 0x1400_0000;
    pub(super) const B_COND_MASK: u32 = 0xff00_0010;
    pub(super) const B_COND: u32 = 0x5400_0000;
    pub(super) const CB_MASK: u32 = 0x7e00_0000;
    pub(super) const CB: u32 = 0x3400_0000;
    pub(super) const RET_MASK: u32 = 0xffff_fc1f;
    pub(super) const RET: u32 = 0xd65f_0000;
    pub(super) const RETAA: u32 = 0xd65f_0bff;
    pub(super) const RETAB: u32 = 0xd65f_0fff;
    pub(super) const BRANCH_BITS: u32 = 26;
    pub(super) const CONDITIONAL_BITS: u32 = 19;
    pub(super) const CONDITIONAL_SHIFT: u32 = 5;
}

#[cfg(target_arch = "aarch64")]
use branch_encoding::*;

#[cfg(target_arch = "aarch64")]
/// Scans one physical block of A64 code from `start` to `end`: records each direct branch's target
/// in `actual`, and reports whether the block ends in a terminal instruction (unconditional branch or return).
fn scan_block_branches(bytes: &[u8], start: u32, end: u32, actual: &mut Vec<(u32, u32)>) -> bool {
    let mut terminal = false;
    for pc in (start..end).step_by(std::mem::size_of::<u32>()) {
        let word = u32::from_le_bytes(
            bytes[pc as usize..pc as usize + std::mem::size_of::<u32>()]
                .try_into()
                .unwrap(),
        );
        let branch = if word & B_MASK == B {
            terminal = true;
            Some((word, BRANCH_BITS))
        } else if word & B_COND_MASK == B_COND || word & CB_MASK == CB {
            Some((word >> CONDITIONAL_SHIFT, CONDITIONAL_BITS))
        } else {
            None
        };
        if let Some((immediate, bits)) = branch {
            let signed = ((immediate << (u32::BITS - bits)) as i32) >> (u32::BITS - bits);
            actual.push((
                start,
                (i64::from(pc) + i64::from(signed) * std::mem::size_of::<u32>() as i64) as u32,
            ));
        }
        terminal |= word & RET_MASK == RET || word == RETAA || word == RETAB;
        if terminal {
            break;
        }
    }
    terminal
}

#[cfg(target_arch = "aarch64")]
fn assert_aarch64_cfg_edges(code: &cranelift_codegen::CompiledCode) {
    let bytes = code.buffer.data();
    let mut actual = Vec::new();
    for (index, &start) in code.bb_starts.iter().enumerate() {
        let end = code
            .bb_starts
            .get(index + 1)
            .copied()
            .unwrap_or(bytes.len() as u32);
        let terminal = scan_block_branches(bytes, start, end, &mut actual);
        if !terminal && end < bytes.len() as u32 {
            actual.push((start, end));
        }
    }
    actual.sort_unstable();
    actual.dedup();
    let mut recorded = code.bb_edges.clone();
    recorded.sort_unstable();
    recorded.dedup();
    assert_eq!(
        recorded,
        actual,
        "machine CFG must follow physical blocks: starts{:?}, bytes{:x?}, {:?}",
        code.bb_starts,
        bytes
            .as_chunks::<{ std::mem::size_of::<u32>() }>()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect::<Vec<_>>(),
        code.vcode
    );
}

pub(crate) fn semantic_vm(source: &str) -> Vm {
    let program = quench_runtime::Engine::specialize(source, "semantic-entry.js").unwrap();
    semantic_program(program)
}

fn semantic_program(program: ResidualProgram) -> Vm {
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
    vm.initialize_for_snapshot(&program).unwrap();
    let program = vm.programs.get(ProgramId::MAIN).unwrap();
    let body = program.function(0);
    let mut frame = Box::new(Frame::empty(ProgramId::MAIN, 0));
    frame
        .registers
        .resize(usize::from(body.registers), Value::UNDEFINED);
    frame
        .locals
        .resize(usize::from(body.locals), Value::UNDEFINED);
    frame.initialized_registers = frame.registers.len();
    vm.frames.push(frame);
    vm.active_registers = vm.frames[0].registers.as_mut_ptr();
    vm
}

fn semantic_instruction(vm: &Vm, opcode: Op) -> (usize, WideInstruction) {
    let program = vm.programs.get(ProgramId::MAIN).unwrap();
    let body = program.function(0);
    body.code
        .iter()
        .copied()
        .enumerate()
        .find_map(|(pc, packed)| {
            let instruction = body.widened(packed);
            (instruction.op() == opcode).then_some((pc, instruction))
        })
        .expect("test operation exists")
}

fn invoke_semantic(
    vm: &mut Vm,
    pc: usize,
    entry: unsafe extern "C" fn(*mut std::ffi::c_void, u64, *const u64, *mut u64) -> i64,
) -> (i64, u64, Option<JsNativeStep>) {
    let program = vm.programs.get(ProgramId::MAIN).unwrap();
    let body = program.function(0);
    let instruction = body.widened(body.code[pc]);
    let operands = quench_runtime::NativeJsOperands::new(
        instruction.a(),
        instruction.b(),
        instruction.c(),
        instruction.imm(),
    );
    with_semantic_context(vm, pc, |context, result| {
        // SAFETY: the context owner roots the frame; operands and result live through this call.
        unsafe { entry(context.cast(), pc as u64, operands.as_ptr(), result) }
    })
}

fn with_semantic_context(
    vm: &mut Vm,
    pc: usize,
    run: impl FnOnce(*mut CallContext, *mut u64) -> i64,
) -> (i64, u64, Option<JsNativeStep>) {
    JsStepDispatch::with(vm, ProgramId::MAIN, 0, pc, false, true, |activation, vm| {
        let dispatch = &mut *activation;
        let mut context = CallContext::native_adapter(
            (dispatch as *mut JsStepDispatch).cast(),
            vm.execution_interrupt.attention_flag(),
            None,
        );
        let vm = vm as *mut Vm;
        context.vm = vm.cast();
        dispatch.bind_native_storage(vm);
        context.program = ProgramId::MAIN;
        let mut result = 0;
        let status = run(&mut context, &mut result);
        (status, result, dispatch.outcome.take())
    })
    .unwrap()
}
