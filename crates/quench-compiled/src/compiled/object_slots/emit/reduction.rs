//! Provision temporary host code for a closed row. The row owns all
//! control flow, register semantics and the specialization budget.
use crate::compiled::{code_heap, object_slots};
use code_heap::{CodeMemory, CodeMemoryOps1};
use cranelift_codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, jit_backend};
use quench_runtime::staged::{
    Stage,
    abstract_program::{Kernel, Reduction},
    flow::FlowStage,
};

impl Reduction for super::Emit<'_, '_> {
    #[cold]
    fn evaluate(kernel: &Kernel<'_>) -> Option<u64> {
        let isa = jit_backend::target_isa()?;
        let mut signature = ir::Signature::new(isa.default_call_conv());
        signature.returns.push(ir::AbiParam::new(types::I64));
        let mut function =
            ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature);
        let mut context = FunctionBuilderContext::new();
        let mut builder = Builder::new(&mut function, &mut context);
        let entry = builder.create_block();
        builder.switch_to_block(entry);
        provision(&mut builder, kernel)?;
        builder.seal_all_blocks();
        builder.finalize(isa.frontend_config());
        let bytes = code_heap::closed_code(function, isa.as_ref(), None)?;
        let code = CodeMemory::new(&bytes)?;
        // SAFETY: the kernel's single word result and empty input use the
        // host C ABI. Publication rejects relocations and outlives the call.
        let run = unsafe {
            std::mem::transmute::<*mut u8, unsafe extern "C" fn() -> u64>(code.pointer())
        };
        Some(unsafe { run() })
    }
}

#[cold]
fn provision(builder: &mut Builder<'_>, kernel: &Kernel<'_>) -> Option<()> {
    let (count, width) = kernel.shape();
    let mut blocks = Vec::with_capacity(count);
    for _ in 0..count {
        let block = builder.create_block();
        for _ in 0..width {
            builder.append_block_param(block, types::I64);
        }
        blocks.push(block);
    }
    let miss = builder.create_block();
    let mut stage = object_slots::emit(builder);
    kernel.emit(&mut stage, &blocks, miss, |s, b| {
        s.builder.switch_to_block(b);
        s.builder.block_params(b).to_vec()
    })?;
    stage.builder.switch_to_block(miss);
    let declined = stage.constant(0);
    stage.ret(&[declined]);
    Some(())
}

use quench_runtime::ResidualProgram;
use quench_runtime::staged::DecodeContext;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::AbstractFrame;
use quench_runtime::staged::abstract_program;
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::vm::specializer::Specializer;

/// Specialize from one entry's register facts. The caller chooses the
/// scope of those facts and the storage policy for the result.
struct Rows<'a, 'p> {
    facts: &'a mut Abstract,
    context: DecodeContext<'p>,
    entry: (u32, AbstractFrame),
}

impl super::Emit<'_, '_> {
    pub fn rows<'a, 'p>(
        facts: &'a mut Abstract,
        context: DecodeContext<'p>,
        entry: (u32, AbstractFrame),
    ) -> impl Specializer<Residual = Vec<Option<Solved>>> {
        Rows {
            facts,
            context,
            entry,
        }
    }
}

impl Specializer for Rows<'_, '_> {
    type Residual = Vec<Option<Solved>>;

    fn specialize(self, program: &ResidualProgram) -> Result<Self::Residual, String> {
        let (index, frame) = self.entry;
        let source = index as usize;
        if source >= program.functions.len()
            || frame.slots.len() != usize::from(program.lowered_function(source).registers)
        {
            return Err("entry facts do not match the function's register window".into());
        }
        Ok(abstract_program::project_with::<super::Emit<'_, '_>>(
            self.facts,
            program,
            self.context,
            (index, frame),
        ))
    }
}

impl super::Emit<'_, '_> {
    pub(crate) fn closed_rows(
        stage: quench_runtime::staged::closed_world::Stage,
        set: &quench_runtime::staged::program_set::ProgramSet<'_>,
        roots: &[u32],
    ) -> Result<quench_runtime::staged::closed_world::ClosedWorld, String> {
        quench_runtime::staged::closed_world::solve_with::<Self>(stage, set, roots)
    }
}
