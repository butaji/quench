//! The in-memory module: each op's Block printed as a function of the tail convention
//! `(vm, pc, base) -> Status`, its `rt` Blocks as functions of their own, all compiled in
//! milliseconds. An op whose Block uses what the printer does not handle is left out (its
//! reason reported), so the host keeps its own handler for it.

use crate::hash::FastMap;

use cranelift_codegen::Context;
use cranelift_codegen::ir::{self, AbiParam, InstBuilder, MemFlagsData, types};
use cranelift_codegen::isa::CallConv;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITMemoryProvider, JITModule};
use cranelift_module::{FuncId, Linkage, Module};

use crate::clif::R;
use crate::clif::cx::{Cx, Known, Path};
use crate::clif::host::Host;
use crate::block::Ref;
use crate::clif::model::Program;

/// Parameters of a handler: vm, pc, base.
pub const HANDLER_PARAMS: usize = 3;


/// The cell an op's operand leaves imply (`ops::operands` of the Rust printer, derived again here
/// from the same leaves and checked against the host's layout).
#[derive(Clone, Copy)]
pub struct Cell {
    pub words: usize,
    pub konst_at: usize,
}

pub fn cell(host: &Host, prog: &Program, body: Ref) -> Cell {
    let mut ls = Vec::new();
    prog.leaves(body, &mut ls);
    let has = |k: &str| usize::from(ls.iter().any(|(kind, _)| kind == k));
    let (head, site_words) = (host.layout.head, host.layout.site_words);
    let (jumps, konst, cached) = (has("j"), has("k"), has("s"));
    Cell { words: head + jumps + konst + cached * site_words, konst_at: head + jumps }
}

pub fn handler_sig(module: &JITModule, params: usize) -> ir::Signature {
    let mut sig = module.make_signature();
    sig.call_conv = CallConv::Tail;
    sig.params = vec![AbiParam::new(types::I64); params];
    sig.returns = vec![AbiParam::new(types::I8)];
    sig
}

pub struct Jit {
    pub(crate) module: JITModule,
    pub(crate) ctx: Context,
    pub(crate) fctx: FunctionBuilderContext,
}

pub type Declared = Vec<(String, FuncId)>;

/// The trampolines an image carries after its handlers: `ql_enter_c`, `ql_stub_c`, `ql_tier_c`.
pub const TRAMPOLINES: usize = 3;

/// One function to print: the handler or cold handler `name` (with `body`) of cell `cell`, which
/// belongs to the op `op`.
pub(crate) struct Piece<'a> {
    pub op: &'a str,
    pub name: &'a str,
    pub body: &'a [Ref],
    pub cell: &'a Cell,
}

fn make_jit_module(provider: Option<Box<dyn JITMemoryProvider + Send>>, syms: &[(&str, usize)]) -> R<JITModule> {
    let mut flags = settings::builder();
    for (k, v) in [
        ("opt_level", "speed"),
        // Cranelift's x64 tail calls (every handler and region dispatch) need frame pointers: without
        // them it panics in emit ("the current implementation relies on them being present").
        ("preserve_frame_pointers", "true"),
        ("enable_alias_analysis", "true"),
        ("enable_verifier", "false"),
    ] {
        flags.set(k, v).map_err(|e| format!("cranelift flag {k}: {e}"))?;
    }
    let isa = cranelift_native::builder().map_err(|e| e.to_string())?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())?;
    let mut builder = JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
    for &(name, addr) in syms {
        builder.symbol(name, addr as *const u8);
    }
    if let Some(p) = provider {
        builder.memory_provider(p);
    }
    Ok(JITModule::new(builder))
}

impl Jit {
    /// A module in memory of the system's choosing, or of `provider`'s, with the host's shims and
    /// callbacks bound as direct symbols.
    pub fn new(provider: Option<Box<dyn JITMemoryProvider + Send>>, host: &Host) -> R<Jit> {
        let owned: Vec<(String, usize)> = host.shims.iter().map(|s| (format!("ql_shim_{}", s.name), s.addr)).collect();
        let bridge = host.bridge.map(|a| ("ql_bridge", a));
        let refs: Vec<(&str, usize)> = owned.iter().map(|(n, a)| (n.as_str(), *a)).chain(host.callbacks).chain(bridge).collect();
        Ok(Jit {
            module: make_jit_module(provider, &refs)?,
            ctx: Context::new(),
            fctx: FunctionBuilderContext::new(),
        })
    }

    /// Prints and compiles the handler of every op and variant the host lists, in its order, and the
    /// trampolines: the addresses, and the module, returned with the code so it stays mapped.
    pub fn compile(mut self, host: &Host, prog: &Program) -> R<(Vec<usize>, [usize; TRAMPOLINES], JITModule)> {
        let mut ids = Vec::new();
        for (name, words) in &host.handlers {
            let body = prog.op(name).ok_or_else(|| format!("no Block for handler {name}"))?;
            ids.push(self.op(host, prog, name, body, *words).map_err(|e| format!("{name}: {e}"))?);
        }
        let tramps = define_trampolines(&mut self.module, &mut self.ctx, &mut self.fctx)?;
        self.module.finalize_definitions().map_err(|e| e.to_string())?;
        let entry = |id| self.module.get_finalized_function(id) as usize;
        Ok((ids.into_iter().map(entry).collect(), tramps.map(entry), self.module))
    }

    /// One handler, then the cold handlers it names (and theirs).
    fn op(&mut self, host: &Host, prog: &Program, op: &str, body: Ref, words: usize) -> R<FuncId> {
        let c = cell(host, prog, body);
        if c.words != words {
            return Err(format!("cell of {words} words in the host, {} in the Blocks (a layout edit needs a rebuild)", c.words));
        }
        let entry = self.declare(op)?;
        let mut declared: Declared = vec![(op.to_string(), entry)];
        let mut work = vec![(op.to_string(), vec![body])];
        while let Some((name, body)) = work.pop() {
            work.extend(self.function(host, prog, Piece { op, name: &name, body: &body, cell: &c }, &mut declared)?);
        }
        Ok(entry)
    }

    pub(crate) fn declare(&mut self, name: &str) -> R<FuncId> {
        let sig = handler_sig(&self.module, HANDLER_PARAMS);
        self.module.declare_function(&format!("h_{name}"), Linkage::Local, &sig).map_err(|e| e.to_string())
    }

    /// Prints one function; returns the `rt` Blocks it named.
    pub(crate) fn function(&mut self, host: &Host, prog: &Program, piece: Piece<'_>, declared: &mut Declared) -> R<Vec<(String, Vec<Ref>)>> {
        let Piece { op, name, body, cell: c } = piece;
        let id = declared.iter().find(|(n, _)| n == name).map(|(_, id)| *id).ok_or("undeclared function")?;
        self.ctx.func.signature = handler_sig(&self.module, HANDLER_PARAMS);
        let mut b = FunctionBuilder::new(&mut self.ctx.func, &mut self.fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let [vm, pc, base] = b.block_params(entry)[..] else { return Err("handler parameters".into()) };
        let handler_sig = b.import_signature(handler_sig(&self.module, HANDLER_PARAMS));
        let mut cx = Cx { b, host, prog, op, words: c.words, konst_at: c.konst_at, vm, pc, base, slot: None, temps: FastMap::default(), vars: Vec::new(), proved: Vec::new(), module: &mut self.module, colds: Vec::new(), declared, shim_refs: FastMap::default(), handler_sig, path: Path { restart: (name == op).then(|| body.to_vec()), ..Path::default() }, tail: true, fields: Vec::new(), region: None, known: Known::default() };
        let flow = cx.seq(body, false)?;
        if !flow.ends {
            cx.dispatch_next();
        }
        let colds = std::mem::take(&mut cx.colds);
        cx.b.seal_all_blocks();
        let target = cx.module.target_config();
        cx.b.finalize(target);
        let shown = std::env::var("QX_CLIF_ASM").is_ok_and(|n| n == name);
        self.ctx.set_disasm(shown);
        self.module.define_function(id, &mut self.ctx).map_err(|e| format!("{name}: {e}"))?;
        if let Some(code) = self.ctx.compiled_code().and_then(|c| c.vcode.as_ref()).filter(|_| shown) {
            eprintln!("{name}:\n{code}");
        }
        self.module.clear_context(&mut self.ctx);
        Ok(colds.into_iter().map(|c| (c.name, c.body)).collect())
    }
}


/// Defines the trampolines in `module`, which binds `ql_stub_translate` and `ql_tier_up` (the
/// callbacks of the host): `ql_enter_c` (C ABI to the tail convention), `ql_stub_c` (tail to C
/// translate, then the translated handler), and `ql_tier_c` (tail to C tier-up, then the handler it
/// returns). Their ids, in that order; the caller finalizes the module.
pub fn define_trampolines(module: &mut JITModule, ctx: &mut Context, fctx: &mut FunctionBuilderContext) -> R<[FuncId; TRAMPOLINES]> {
    let tail_sig_def = handler_sig(module, HANDLER_PARAMS);

    // ql_enter_c(vm, pc, base) -> Status (C ABI -> tail handler call)
    let mut enter_sig = module.make_signature();
    enter_sig.params = vec![AbiParam::new(types::I64); HANDLER_PARAMS];
    enter_sig.returns = vec![AbiParam::new(types::I8)];
    let enter_id = module.declare_function("ql_enter_c", Linkage::Export, &enter_sig).map_err(|e| e.to_string())?;
    ctx.func.signature = enter_sig;
    {
        let mut b = FunctionBuilder::new(&mut ctx.func, fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let [vm, pc, base] = b.block_params(entry)[..] else { return Err("enter params".into()) };
        let h = b.ins().load(types::I64, MemFlagsData::trusted(), pc, 0);
        let tsig = b.import_signature(tail_sig_def.clone());
        let call = b.ins().call_indirect(tsig, h, &[vm, pc, base]);
        let status = b.inst_results(call)[0];
        b.ins().return_(&[status]);
        b.seal_all_blocks();
        b.finalize(module.target_config());
    }
    module.define_function(enter_id, ctx).map_err(|e| e.to_string())?;
    module.clear_context(ctx);

    // ql_stub_c(vm, pc, base) -> Status (tail -> C translate -> tail handler)
    let mut tr_sig = module.make_signature();
    tr_sig.params = vec![AbiParam::new(types::I64), AbiParam::new(types::I64)];
    tr_sig.returns = vec![AbiParam::new(types::I64)];
    let tr_id = module.declare_function("ql_stub_translate", Linkage::Import, &tr_sig).map_err(|e| e.to_string())?;
    let stub_id = module.declare_function("ql_stub_c", Linkage::Export, &tail_sig_def).map_err(|e| e.to_string())?;
    ctx.func.signature = tail_sig_def.clone();
    {
        let mut b = FunctionBuilder::new(&mut ctx.func, fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let [vm, pc, base] = b.block_params(entry)[..] else { return Err("stub params".into()) };
        let tr_ref = module.declare_func_in_func(tr_id, b.func);
        let call = b.ins().call(tr_ref, &[vm, pc]);
        let new_pc = b.inst_results(call)[0];
        let h = b.ins().load(types::I64, MemFlagsData::trusted(), new_pc, 0);
        let tsig = b.import_signature(tail_sig_def.clone());
        b.ins().return_call_indirect(tsig, h, &[vm, new_pc, base]);
        b.seal_all_blocks();
        b.finalize(module.target_config());
    }
    module.define_function(stub_id, ctx).map_err(|e| e.to_string())?;
    module.clear_context(ctx);

    // ql_tier_c(vm, pc, base) -> Status (tail -> C tier_up -> tail handler, the handler it returns)
    let mut up_sig = module.make_signature();
    up_sig.params = vec![AbiParam::new(types::I64), AbiParam::new(types::I64)];
    up_sig.returns = vec![AbiParam::new(types::I64)];
    let up_id = module.declare_function("ql_tier_up", Linkage::Import, &up_sig).map_err(|e| e.to_string())?;
    let tier_id = module.declare_function("ql_tier_c", Linkage::Export, &tail_sig_def).map_err(|e| e.to_string())?;
    ctx.func.signature = tail_sig_def.clone();
    {
        let mut b = FunctionBuilder::new(&mut ctx.func, fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let [vm, pc, base] = b.block_params(entry)[..] else { return Err("tier params".into()) };
        let up_ref = module.declare_func_in_func(up_id, b.func);
        let call = b.ins().call(up_ref, &[vm, pc]);
        let h = b.inst_results(call)[0];
        let tsig = b.import_signature(tail_sig_def.clone());
        b.ins().return_call_indirect(tsig, h, &[vm, pc, base]);
        b.seal_all_blocks();
        b.finalize(module.target_config());
    }
    module.define_function(tier_id, ctx).map_err(|e| e.to_string())?;
    module.clear_context(ctx);
    Ok([enter_id, stub_id, tier_id])
}
