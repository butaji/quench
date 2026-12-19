//! The in-memory module: each op's Block printed as a function of the tail convention
//! `(vm, pc, base) -> Status`, its `rt` Blocks as functions of their own, all compiled in
//! milliseconds. An op whose Block uses what the printer does not handle is left out (its
//! reason reported), so the host keeps its own handler for it.

use std::collections::HashMap;

use cranelift_codegen::Context;
use cranelift_codegen::ir::{self, AbiParam, types};
use cranelift_codegen::isa::CallConv;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITMemoryProvider, JITModule};
use cranelift_module::{FuncId, Linkage, Module, ModuleReloc};

use crate::clif::{R, frame};
use crate::clif::cx::{Cx, Path};
use crate::clif::host::Host;
use crate::block::Ref;
use crate::clif::model::Program;

/// Parameters of a handler: vm, pc, base.
pub const HANDLER_PARAMS: usize = 3;


/// The cell an op's operand leaves imply (`ops::operands` of the Rust printer, derived again here
/// from the same leaves and checked against the host's layout).
struct Cell {
    words: usize,
    konst_at: usize,
}

fn cell(host: &Host, prog: &Program, body: Ref) -> Cell {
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
    module: JITModule,
    /// Where each function defined so far is entered, past its frame setup when it has none.
    entries: HashMap<FuncId, u32>,
}

pub type Declared = Vec<(String, FuncId)>;

impl Jit {
    /// A module in memory of the system's choosing, or of `provider`'s.
    pub fn new(provider: Option<Box<dyn JITMemoryProvider + Send>>) -> R<Jit> {
        let mut flags = settings::builder();
        for (k, v) in [("opt_level", "speed"), ("preserve_frame_pointers", "true"), ("enable_verifier", "false")] {
            flags.set(k, v).map_err(|e| format!("cranelift flag {k}: {e}"))?;
        }
        let isa = cranelift_native::builder().map_err(|e| e.to_string())?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())?;
        let mut builder = JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
        if let Some(p) = provider {
            builder.memory_provider(p);
        }
        Ok(Jit { module: JITModule::new(builder), entries: HashMap::new() })
    }

    /// Prints and compiles the handler of every op and variant the host lists, in its order: the
    /// addresses, and the module, returned with the code so it stays mapped.
    pub fn compile(mut self, host: &Host, prog: &Program) -> R<(Vec<usize>, JITModule)> {
        let mut ids = Vec::new();
        for (name, words) in &host.handlers {
            let body = prog.op(name).ok_or(format!("no Block for handler {name}"))?;
            ids.push(self.op(host, prog, name, body, *words).map_err(|e| format!("{name}: {e}"))?);
        }
        self.module.finalize_definitions().map_err(|e| e.to_string())?;
        let entry = |id| self.module.get_finalized_function(id) as usize + self.entries.get(&id).map_or(0, |&o| o as usize);
        Ok((ids.into_iter().map(entry).collect(), self.module))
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
            work.extend(self.function(host, prog, op, &name, &body, &c, &mut declared)?);
        }
        Ok(entry)
    }

    /// Compiles `ctx` as `id`, without its frame when it needs none (`frame::elide`).
    fn define(&mut self, id: FuncId, ctx: &mut Context) -> R<()> {
        let isa = self.module.isa();
        ctx.compile(isa, &mut Default::default()).map_err(|e| format!("{:?}", e.inner))?;
        let code = ctx.compiled_code().ok_or("no code")?;
        let mut relocs: Vec<ModuleReloc> = code.buffer.relocs().iter().map(|r| ModuleReloc::from_mach_reloc(r, &ctx.func, id)).collect();
        let align = u64::from(code.buffer.min_alignment);
        let (bytes, entry) = frame::elide(&ctx.func, code, &mut relocs).unwrap_or_else(|| (code.code_buffer().to_vec(), 0));
        self.entries.insert(id, entry);
        self.module.define_function_bytes(id, align, &bytes, &relocs).map_err(|e| e.to_string())
    }

    fn declare(&mut self, name: &str) -> R<FuncId> {
        let sig = handler_sig(&self.module, HANDLER_PARAMS);
        self.module.declare_function(&format!("h_{name}"), Linkage::Local, &sig).map_err(|e| e.to_string())
    }

    /// Prints one function; returns the `rt` Blocks it named.
    #[allow(clippy::too_many_arguments)]
    fn function(&mut self, host: &Host, prog: &Program, op: &str, name: &str, body: &[Ref], c: &Cell, declared: &mut Declared) -> R<Vec<(String, Vec<Ref>)>> {
        let id = declared.iter().find(|(n, _)| n == name).map(|(_, id)| *id).ok_or("undeclared function")?;
        let mut ctx = Context::new();
        ctx.func.signature = handler_sig(&self.module, HANDLER_PARAMS);
        let mut fctx = FunctionBuilderContext::new();
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let [vm, pc, base] = b.block_params(entry)[..] else { return Err("handler parameters".into()) };
        let handler_sig = b.import_signature(handler_sig(&self.module, HANDLER_PARAMS));
        let mut cx = Cx { b, host, prog, op, words: c.words, konst_at: c.konst_at, vm, pc, base, slot: None, temps: HashMap::new(), vars: Vec::new(), proved: Vec::new(), module: &mut self.module, colds: Vec::new(), declared, sigs: HashMap::new(), handler_sig, path: Path { restart: (name == op).then(|| body.to_vec()), ..Path::default() }, tail: true, fields: Vec::new() };
        let flow = cx.seq(body, false)?;
        if !flow.ends {
            cx.dispatch_next();
        }
        let colds = std::mem::take(&mut cx.colds);
        cx.b.seal_all_blocks();
        let target = cx.module.target_config();
        cx.b.finalize(target);
        let shown = std::env::var("QX_CLIF_ASM").is_ok_and(|n| n == name);
        ctx.set_disasm(shown);
        self.define(id, &mut ctx).map_err(|e| format!("{name}: {e}"))?;
        if let Some(code) = ctx.compiled_code().and_then(|c| c.vcode.as_ref()).filter(|_| shown) {
            eprintln!("{name}:\n{code}");
        }
        self.module.clear_context(&mut ctx);
        Ok(colds.into_iter().map(|c| (c.name, c.body)).collect())
    }
}
