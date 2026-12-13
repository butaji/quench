//! Compiled-tier regressions: loop induction.
use crate::compiled::CallContext;
use crate::engine_prelude::engine_types::{JIT_NATIVE_ENTRY_SAMPLE_INTERVAL, JsStepDispatch};
use cranelift_codegen::ir::{self, UserFuncName};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use crate::compiled::guard_setup::poll_address;

use crate::compiled_ext_traits::*;

use cranelift_codegen::ir::InstBuilder;
use super::*;

#[path = "loop_induction/rotated_countdown.rs"]
mod rotated_countdown;

fn assert_polls_stay_separate(native: &ir::Function, header: ir::Block, owners: &[ir::Value]) {
    let polls: Vec<_> = native
        .layout
        .block_insts(header)
        .filter(|&inst| native.dfg.insts[inst].opcode() == ir::Opcode::AtomicLoad)
        .collect();
    assert_eq!(
        polls.len(),
        2,
        "poll reads must remain separate observable operations"
    );
    for inst in polls {
        assert_eq!(native.dfg.inst_args(inst), &[owners[0]]);
    }
}

#[test]
fn scalar_core_binds_poll_pointer_before_loop_but_keeps_atomic_reads() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let signature = native_entry_signature(isa.pointer_type(), isa.default_call_conv());
    let mut native =
        ir::Function::with_name_signature(UserFuncName::testcase("bound_poll"), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut native, &mut context);
    let entry = builder.create_block();
    let header = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let activation = builder.block_params(entry)[0];
    // The old address establishes fault-poll availability, not executable identity.
    let interrupt = quench_runtime::ExecutionInterrupt::default();
    let Some(address) = poll_address(&interrupt) else {
        return;
    };
    let mut core = RegionCore::new(builder, activation, Some(address));
    core.ins().jump(header, &[]);
    core.switch_to_block(header);
    core.interrupt_safepoint();
    core.interrupt_safepoint();
    core.ins().jump(header, &[]);
    core.seal_all_blocks();
    core.into_builder().finalize(isa.frontend_config());
    cranelift_codegen::verify_function(&native, &*isa).unwrap();
    let owners: Vec<_> = native.layout.block_insts(entry).filter(|&inst| matches!(native.dfg.insts[inst], ir::InstructionData::Load { arg, offset, .. }
            if arg == activation && i32::from(offset) == std::mem::offset_of!(CallContext, head.poll_start) as i32)).map(|inst| native.dfg.inst_results(inst)[0]).collect();
    assert_eq!(
        owners.len(),
        1,
        "bind the activation's pointer once before the loop"
    );
    assert_polls_stay_separate(&native, header, &owners);
}

#[path = "loop_induction/sparse_analysis.rs"]
mod sparse_analysis;
