//! Lowering of one function into Cranelift IR, and the host ISA it compiles for.

use cranelift_codegen::CodegenError;
use cranelift_codegen::ir::{self, UserFuncName, Value};
use cranelift_codegen::isa::{OwnedTargetIsa, TargetIsa};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};

use crate::slots::ir_signature;
use crate::{Clif, Edges, Sink};

/// Name of the shared setting that selects the optimisation level.
const OPT_LEVEL_SETTING: &str = "opt_level";
/// Optimisation level of every function: code quality over compile time.
const OPT_LEVEL: &str = "speed";
/// User-name namespace of the lowered functions. `ModuleSink` names functions by symbol, so this is
/// only the IR name.
pub(crate) const BLOCK_NAMESPACE: u32 = 0;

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
/// parameters and returns them, and the finished function goes to `sink`. Returns the blocks
/// the function calls directly, so a driver can lower the closed world they span.
pub fn lower<S: Sink, E>(
    sink: &mut S,
    isa: &dyn TargetIsa,
    id: u32,
    signature: &quench_machine::Signature,
    edges: Edges,
    body: impl FnOnce(&mut Clif<'_, S>, &[Value]) -> Result<(), E>,
) -> Result<Vec<u32>, E> {
    let ir_sig = ir_signature(signature, isa.default_call_conv(), isa.pointer_type());
    lower_with(sink, isa, id, ir_sig, edges, body)
}

/// Lower one function named `id` with the Cranelift signature `ir_sig`, which the caller derives
/// from whatever ABI the function has. Otherwise as [`lower`].
pub(crate) fn lower_with<S: Sink, E>(
    sink: &mut S,
    isa: &dyn TargetIsa,
    id: u32,
    ir_sig: ir::Signature,
    edges: Edges,
    body: impl FnOnce(&mut Clif<'_, S>, &[Value]) -> Result<(), E>,
) -> Result<Vec<u32>, E> {
    let name = UserFuncName::user(BLOCK_NAMESPACE, id);
    let mut func = ir::Function::with_name_signature(name, ir_sig);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut func, &mut context);
    let params = enter_entry(&mut builder);
    let mut clif = Clif::new(builder, &mut *sink, edges, isa.pointer_type());
    body(&mut clif, &params)?;
    let Clif {
        mut builder,
        callees,
        ..
    } = clif;
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    sink.define(isa, id, func);
    Ok(callees)
}

/// Create, enter and seal the entry block; return the function's parameters.
fn enter_entry(builder: &mut FunctionBuilder<'_>) -> Vec<Value> {
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.seal_block(entry);
    builder.block_params(entry).to_vec()
}
