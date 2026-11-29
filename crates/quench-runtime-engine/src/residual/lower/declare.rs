//! The module declarations and function definitions of a planned program. This is the only part
//! that knows a concrete `cranelift_module::Module`; the lowering is generic over it.

use std::cell::RefCell;

use cranelift_codegen::ir::{AbiParam, Signature, types};
use cranelift_frontend::FunctionBuilderContext;
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module};
use quench_runtime::bytecode::ResidualProgram;

use super::super::plan::{Plan, WORD_BYTES};
use super::Body;

/// The bump arena's size and one global's word.
const ARENA_BYTES: usize = 64 * 1024;
const GLOBAL_BYTES: usize = 4;

/// The declarations a lowered program names.
pub(crate) struct Declared {
    pub(super) functions: Vec<FuncId>,
    pub(crate) write: Option<FuncId>,
    pub(crate) puts: Option<FuncId>,
    /// Global atoms and their data records, sorted by atom.
    pub(super) globals: Vec<(u32, DataId)>,
    pub(super) arena: Option<DataId>,
    pub(super) cursor: Option<DataId>,
    /// Function handles by function id, string handles by constant index, environment slots.
    pub(super) funcs: DataId,
    pub(super) strings: DataId,
    pub(super) env: DataId,
    pub(super) memset: FuncId,
    pub(super) abort: FuncId,
}

/// Lowers every planned function and `main` into `module`.
pub fn lower<M: Module>(module: &mut M, program: &ResidualProgram, plan: &Plan) -> Result<(), String> {
    let declared = declare(module, program, plan)?;
    for id in 0..plan.functions.len() {
        define_function(module, program, plan, &declared, id as u32)?;
    }
    Ok(())
}

/// Declares the imports, data records and functions the plan names.
fn declare<M: Module>(module: &mut M, program: &ResidualProgram, plan: &Plan) -> Result<Declared, String> {
    let pointer = module.target_config().pointer_type();
    let puts = declare_puts(module, program, plan, pointer)?;
    let write = declare_write_if_needed(module, plan, pointer)?;
    let (arena, cursor) = declare_arena(module, plan)?;
    let funcs = data(module, "qfuncs", plan.functions.len() * WORD_BYTES as usize)?;
    let strings = data(module, "qstrings", program.constants.len() * WORD_BYTES as usize)?;
    let env = data(module, "qenv", (plan.env_slots as usize + 1) * WORD_BYTES as usize)?;
    Ok(Declared { functions: declare_functions(module, plan)?, write, puts, globals: declare_globals(module, plan)?, arena, cursor, funcs, strings, env, memset: declare_signature(module, "memset", &[pointer, types::I32, types::I32], Some(pointer))?, abort: declare_signature(module, "abort", &[], None)? })
}

/// The constant print's `puts` import, declared only when a print folds to a constant.
fn declare_puts<M: Module>(module: &mut M, program: &ResidualProgram, plan: &Plan, pointer: cranelift_codegen::ir::Type) -> Result<Option<FuncId>, String> {
    if !super::super::print::constant_print(program, plan) {
        return Ok(None);
    }
    let mut sig = Signature::new(module.isa().default_call_conv());
    sig.params.push(AbiParam::new(pointer));
    sig.returns.push(AbiParam::new(types::I32));
    let puts = module.declare_function("puts", Linkage::Import, &sig).map_err(|error| error.to_string())?;
    Ok(Some(puts))
}

/// The value print's `write` import, declared only when a host call needs it.
fn declare_write_if_needed<M: Module>(module: &mut M, plan: &Plan, pointer: cranelift_codegen::ir::Type) -> Result<Option<FuncId>, String> {
    if plan.functions.iter().any(|function| function.has_hosts()) {
        return Ok(Some(declare_write(module, pointer)?));
    }
    Ok(None)
}

/// The bump arena and its cursor, declared only when a construction needs them.
fn declare_arena<M: Module>(module: &mut M, plan: &Plan) -> Result<(Option<DataId>, Option<DataId>), String> {
    let arena = plan.arena.then(|| data(module, "qarena", ARENA_BYTES)).transpose()?;
    let cursor = plan.arena.then(|| data(module, "qcursor", GLOBAL_BYTES)).transpose()?;
    Ok((arena, cursor))
}

/// One data word per named global, sorted by atom.
fn declare_globals<M: Module>(module: &mut M, plan: &Plan) -> Result<Vec<(u32, DataId)>, String> {
    let mut globals = Vec::with_capacity(plan.globals.len());
    for atom in &plan.globals {
        globals.push((*atom, data(module, &format!("qg_{atom}"), GLOBAL_BYTES)?));
    }
    Ok(globals)
}

/// One i32-returning function per plan entry, `main` exported and the rest local.
fn declare_functions<M: Module>(module: &mut M, plan: &Plan) -> Result<Vec<FuncId>, String> {
    let mut functions = Vec::with_capacity(plan.functions.len());
    for id in 0..plan.functions.len() {
        let mut sig = Signature::new(module.isa().default_call_conv());
        sig.returns.push(AbiParam::new(types::I32));
        if id != 0 {
            sig = function_signature(module, plan.functions[id].params);
        }
        let (name, linkage) = if id == 0 { ("main".to_string(), Linkage::Export) } else { (format!("qfn_{id}"), Linkage::Local) };
        functions.push(module.declare_function(&name, linkage, &sig).map_err(|error| error.to_string())?);
    }
    Ok(functions)
}

/// A libc import with the given parameter and return types.
fn declare_signature<M: Module>(module: &mut M, name: &str, params: &[types::Type], result: Option<types::Type>) -> Result<FuncId, String> {
    let mut sig = Signature::new(module.isa().default_call_conv());
    for param in params {
        sig.params.push(AbiParam::new(*param));
    }
    if let Some(result) = result {
        sig.returns.push(AbiParam::new(result));
    }
    module.declare_function(name, Linkage::Import, &sig).map_err(|error| error.to_string())
}

/// The `write(fd, buffer, length)` import the value print calls.
fn declare_write<M: Module>(module: &mut M, pointer: cranelift_codegen::ir::Type) -> Result<FuncId, String> {
    let mut sig = Signature::new(module.isa().default_call_conv());
    sig.params.push(AbiParam::new(types::I32));
    sig.params.push(AbiParam::new(pointer));
    sig.params.push(AbiParam::new(pointer));
    sig.returns.push(AbiParam::new(pointer));
    module.declare_function("write", Linkage::Import, &sig).map_err(|error| error.to_string())
}

fn main_signature<M: Module>(module: &M) -> Signature {
    let mut sig = Signature::new(module.isa().default_call_conv());
    sig.params.push(AbiParam::new(types::I32));
    sig.params.push(AbiParam::new(module.target_config().pointer_type()));
    sig.returns.push(AbiParam::new(types::I32));
    sig
}

fn function_signature<M: Module>(module: &M, params: u16) -> Signature {
    let mut sig = Signature::new(module.isa().default_call_conv());
    sig.params.push(AbiParam::new(types::I32));
    for _ in 0..params {
        sig.params.push(AbiParam::new(types::I32));
    }
    sig.returns.push(AbiParam::new(types::I32));
    sig
}

fn data<M: Module>(module: &mut M, name: &str, bytes: usize) -> Result<DataId, String> {
    let id = module.declare_data(name, Linkage::Local, true, false).map_err(|error| error.to_string())?;
    let mut context = DataDescription::new();
    context.define_zeroinit(bytes);
    module.define_data(id, &context).map_err(|error| error.to_string())?;
    Ok(id)
}

fn define_function<M: Module>(module: &mut M, program: &ResidualProgram, plan: &Plan, declared: &Declared, id: u32) -> Result<(), String> {
    let function = program.function(id as usize);
    let body = Body { id, plan, declared, program, global_vars: RefCell::new(Vec::new()), constants: RefCell::new(Vec::new()), const_regs: RefCell::new(vec![None; usize::from(function.registers)]), arena_base: RefCell::new(None) };
    let sig = if id == 0 { main_signature(module) } else { function_signature(module, function.params) };
    let mut context = module.make_context();
    context.func.signature = sig;
    let mut builder_context = FunctionBuilderContext::new();
    {
        let mut builder = cranelift_frontend::FunctionBuilder::new(&mut context.func, &mut builder_context);
        body.emit(module, &mut builder)?;
        builder.seal_all_blocks();
        builder.finalize(module.target_config());
    }
    module.define_function(declared.functions[id as usize], &mut context).map_err(|error| error.to_string())?;
    module.clear_context(&mut context);
    Ok(())
}
