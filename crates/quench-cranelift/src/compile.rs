//! Lowering of one function into Cranelift IR, and the host ISA it compiles for.

use cranelift_codegen::CodegenError;
use cranelift_codegen::ir::{self, AbiParam, Block, UserFuncName, Value};
use cranelift_codegen::isa::{OwnedTargetIsa, TargetIsa};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};

use crate::slots::ir_type;
use crate::{Clif, Edges, Sink};

/// Namespace of the user function names: every lowered function is a user function.
const USER_NAMESPACE: u32 = 0;
/// Name of the shared setting that selects the optimisation level.
const OPT_LEVEL_SETTING: &str = "opt_level";
/// Optimisation level of every function: code quality over compile time.
const OPT_LEVEL: &str = "speed";

/// Failure to build the host ISA.
#[derive(Debug)]
pub enum HostIsaError {
    /// Cranelift has no ISA for the host machine.
    Unsupported(&'static str),
    /// A shared setting was rejected.
    Setting(settings::SetError),
    /// The ISA could not be built from the settings.
    Build(CodegenError),
}

/// The ISA of the machine running the compiler, optimised for speed.
pub fn host_isa() -> Result<OwnedTargetIsa, HostIsaError> {
    let mut flags = settings::builder();
    flags
        .set(OPT_LEVEL_SETTING, OPT_LEVEL)
        .map_err(HostIsaError::Setting)?;
    let isa = cranelift_native::builder().map_err(HostIsaError::Unsupported)?;
    isa.finish(settings::Flags::new(flags))
        .map_err(HostIsaError::Build)
}

/// Lower one function named `id` with `signature`: `body` emits its Blocks from the entry
/// parameters, and the finished function goes to `sink`.
pub fn lower<S: Sink>(
    sink: &mut S,
    isa: &dyn TargetIsa,
    id: u32,
    signature: &quench_machine::Signature,
    edges: Edges,
    body: impl FnOnce(&mut Clif<'_, S>, &[Value]),
) {
    let name = UserFuncName::user(USER_NAMESPACE, id);
    let mut func = ir::Function::with_name_signature(name, ir_signature(signature, isa));
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut func, &mut context);
    let (entry, params) = enter_entry(&mut builder);
    let mut clif = Clif::new(builder, &mut *sink, edges, isa.pointer_type());
    clif.current = Some(entry);
    body(&mut clif, &params);
    let Clif { mut builder, .. } = clif;
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    sink.define(isa, id, func);
}

/// Cranelift signature of a quench signature: one ABI parameter or return per slot.
fn ir_signature(signature: &quench_machine::Signature, isa: &dyn TargetIsa) -> ir::Signature {
    let pointer = isa.pointer_type();
    let mut sig = ir::Signature::new(isa.default_call_conv());
    sig.params.extend(
        signature
            .params
            .iter()
            .map(|&slot| AbiParam::new(ir_type(slot, pointer))),
    );
    sig.returns.extend(
        signature
            .results
            .iter()
            .map(|&slot| AbiParam::new(ir_type(slot, pointer))),
    );
    sig
}

/// Create the entry block, make it current with the function's parameters, and seal it.
fn enter_entry(builder: &mut FunctionBuilder<'_>) -> (Block, Vec<Value>) {
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.seal_block(entry);
    let params = builder.block_params(entry).to_vec();
    (entry, params)
}
