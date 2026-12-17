//! The machine code of the hot bodies: one JIT module per program, grown one body at a time. A
//! body is compiled from its owned IR (`ir`) when it gets hot (`lazy`). Each compiled body's
//! address goes into its table slot, which the native calls of the other bodies read at run time.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use cranelift_codegen::Context;
use cranelift_codegen::isa::TargetFrontendConfig;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::FunctionBuilderContext;
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module, default_libcall_names};

use super::emit::{self, Refs};
use super::helpers;
use super::entry;
use super::ir::Body;

/// The entry's type: the context, argument words, the result word's slot; `1` when the result is set.
pub type EntryFn = unsafe extern "C" fn(*mut helpers::Ctx, *const u64, *mut u64) -> i32;

pub struct Hub {
    module: Option<JITModule>,
    /// Each slot's native body address, or zero until the body is compiled.
    pub slots: Box<[AtomicUsize]>,
    /// How many bodies are compiled.
    pub compiled: Rc<Cell<usize>>,
}

impl Hub {
    #[must_use]
    pub fn new(count: usize, compiled: Rc<Cell<usize>>) -> Self {
        Self { module: None, slots: (0..count).map(|_| AtomicUsize::new(0)).collect(), compiled }
    }

    /// Compiles `body` into `slot` and returns its entry. The slot's address is set, so the native
    /// calls of the other bodies reach it.
    pub fn compile(&mut self, slot: usize, body: &Body) -> Result<EntryFn, String> {
        if self.module.is_none() {
            self.module = Some(new_module()?);
        }
        let Some(module) = self.module.as_mut() else { return Err("no module".into()) };
        let (body_id, entry_id) = define_body_and_entry(module, self.slots.as_ptr() as usize, slot, body)?;
        module.finalize_definitions().map_err(|e| e.to_string())?;
        let body_addr = module.get_finalized_function(body_id) as usize;
        let entry_addr = module.get_finalized_function(entry_id);
        self.slots[slot].store(body_addr, Ordering::Relaxed);
        self.compiled.set(self.compiled.get() + 1);
        // SAFETY: the module owns the finalized entry for as long as the hub lives, and the entry
        // was defined with the signature of `EntryFn` (`entry::signature`).
        Ok(unsafe { std::mem::transmute::<*const u8, EntryFn>(entry_addr) })
    }
}

/// Defines the body (`slot`'s code, calling the native bodies through the table at `slots`) and
/// its entry. Returns their ids; the module finalizes them.
fn define_body_and_entry(module: &mut JITModule, slots: usize, slot: usize, body: &Body) -> Result<(FuncId, FuncId), String> {
    let sig = entry::body_signature(body.arity);
    let row = module.declare_function(helpers::ROW_CALL, Linkage::Import, &helpers::row_call_signature()).map_err(|e| e.to_string())?;
    let body_id = module.declare_function(&format!("body{slot}"), Linkage::Local, &sig).map_err(|e| e.to_string())?;
    let config = module.target_config();
    let mut ctx = module.make_context();
    let mut fcx = FunctionBuilderContext::new();
    ctx.func.signature = sig;
    let refs = Refs { row: module.declare_func_in_func(row, &mut ctx.func), slots };
    emit::define(&mut ctx.func, &mut fcx, config, &refs, body);
    module.define_function(body_id, &mut ctx).map_err(|e| format!("{e:?}"))?;
    module.clear_context(&mut ctx);
    let entry_id = define_entry(module, &mut ctx, &mut fcx, config, body_id, body.arity)?;
    Ok((body_id, entry_id))
}

fn new_module() -> Result<JITModule, String> {
    let mut flags = settings::builder();
    flags.set("opt_level", "speed").map_err(|e| e.to_string())?;
    let isa = cranelift_native::builder()?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())?;
    let mut builder = JITBuilder::with_isa(isa, default_libcall_names());
    builder.symbol(helpers::ROW_CALL, helpers::row_call_address());
    Ok(JITModule::new(builder))
}

/// Defines the entry of `body` (arity `arity`) in `ctx`.
fn define_entry(module: &mut JITModule, ctx: &mut Context, fcx: &mut FunctionBuilderContext, config: TargetFrontendConfig, body: FuncId, arity: usize) -> Result<FuncId, String> {
    ctx.func.signature = entry::signature();
    let callee = module.declare_func_in_func(body, &mut ctx.func);
    entry::define(&mut ctx.func, fcx, config, callee, arity);
    let id = module.declare_anonymous_function(&entry::signature()).map_err(|e| e.to_string())?;
    module.define_function(id, ctx).map_err(|e| format!("{e:?}"))?;
    module.clear_context(ctx);
    Ok(id)
}
