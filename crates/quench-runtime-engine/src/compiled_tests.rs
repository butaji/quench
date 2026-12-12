//! Compiled-tier regressions, by domain.

use super::*;

#[path = "compiled_tests/entries.rs"]
pub(crate) mod entries;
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

#[cfg(target_arch = "aarch64")]
mod branch_encoding {
    // A64 direct branch encodings; this fixture has no calls, jump tables
    // or literal islands. Compare the metadata with actual branch targets.
    pub(super) const B: u32 = 0x1400_0000;
    pub(super) const CB: u32 = 0x3400_0000;
    pub(super) const RET: u32 = 0xd65f_0000;
}

#[cfg(target_arch = "aarch64")]
use branch_encoding::*;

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
    vm.active.registers = vm.frames[0].registers.as_mut_ptr();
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
            vm.execution.interrupt.attention_flag(),
            None,
        );
        let vm = vm as *mut Vm;
        context.vm = vm.cast();
        // SAFETY: `vm` is the live test VM, which outlives the dispatch.
        unsafe { dispatch.bind_native_storage(vm) };
        context.program = ProgramId::MAIN;
        let mut result = 0;
        let status = run(&mut context, &mut result);
        (status, result, dispatch.outcome.take())
    })
    .unwrap()
}
