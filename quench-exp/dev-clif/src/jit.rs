//! The in-memory module: each op's Block printed as a function of the tail convention
//! `(vm, pc, base) -> Status`, its `rt` Blocks as functions of their own, all compiled in
//! milliseconds. An op whose Block uses what the printer does not handle is left out (its
//! reason reported), so the host keeps its own handler for it.

use std::collections::HashMap;

use cranelift_codegen::Context;
use cranelift_codegen::ir::{self, AbiParam, InstBuilder, StackSlotData, StackSlotKind, types};
use cranelift_codegen::isa::CallConv;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITMemoryProvider, JITModule};
use cranelift_module::{FuncId, Linkage, Module};

use crate::R;
use crate::cx::{Cx, SLOT_BYTES};
use crate::host::Host;
use crate::model::{Program, leaves};
use crate::tree::Tree;

/// The slot's alignment as a power of two.
const SLOT_ALIGN_SHIFT: u8 = 3;
/// Parameters of a handler (vm, pc, base); the gate takes the handler to continue at as well.
pub const HANDLER_PARAMS: usize = 3;

pub struct Compiled {
    /// Op index and the address of its compiled handler.
    pub bodies: Vec<(usize, usize)>,
    /// Ops left to the host, with the reason.
    pub skipped: Vec<(String, String)>,
}

/// The cell an op's operand leaves imply (`ops::operands` of the Rust printer, derived again here
/// from the same leaves and checked against the host's layout).
struct Cell {
    words: usize,
    konst_at: usize,
}

fn cell(host: &Host, body: &Tree) -> Cell {
    let mut ls = Vec::new();
    leaves(body, &mut ls);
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
        Ok(Jit { module: JITModule::new(builder) })
    }

    /// Prints and compiles every op the printer handles. The module is returned with the code so it
    /// stays mapped.
    pub fn compile(mut self, host: &Host, prog: &Program) -> R<(Compiled, JITModule)> {
        let mut out = Compiled { bodies: Vec::new(), skipped: Vec::new() };
        let mut ids = Vec::new();
        for (op, body) in prog.ops.iter().filter(|(op, _)| !op.contains(':')) {
            let idx = host.ops.iter().position(|(n, _)| n == op).ok_or(format!("no op {op}"))?;
            match self.op(host, prog, op, body, host.ops[idx].1) {
                Ok(id) => ids.push((idx, id)),
                Err(e) => out.skipped.push((op.clone(), e)),
            }
        }
        self.module.finalize_definitions().map_err(|e| e.to_string())?;
        out.bodies = ids.into_iter().map(|(i, id)| (i, self.module.get_finalized_function(id) as usize)).collect();
        Ok((out, self.module))
    }

    /// One op: its handler, then the cold handlers it names (and theirs). On failure the functions
    /// already declared are defined as stubs so the module still finalizes.
    fn op(&mut self, host: &Host, prog: &Program, op: &str, body: &Tree, words: usize) -> R<FuncId> {
        let c = cell(host, body);
        if c.words != words {
            return Err(format!("cell of {words} words in the host, {} in the Blocks (a layout edit needs a rebuild)", c.words));
        }
        let entry = self.declare(op)?;
        let mut declared: Declared = vec![(op.to_string(), entry)];
        let mut work = vec![(op.to_string(), body.clone())];
        let mut defined = Vec::new();
        while let Some((name, body)) = work.pop() {
            match self.function(host, prog, op, &name, &body, &c, &mut declared) {
                Ok(colds) => {
                    defined.push(name);
                    work.extend(colds);
                }
                Err(e) => {
                    self.stub_undefined(&declared, &defined)?;
                    return Err(e);
                }
            }
        }
        Ok(entry)
    }

    fn declare(&mut self, name: &str) -> R<FuncId> {
        let sig = handler_sig(&self.module, HANDLER_PARAMS);
        self.module.declare_function(&format!("h_{name}"), Linkage::Local, &sig).map_err(|e| e.to_string())
    }

    /// Defines every declared function not yet defined as one that returns at once.
    fn stub_undefined(&mut self, declared: &Declared, defined: &[String]) -> R<()> {
        for (name, id) in declared.iter().filter(|(n, _)| !defined.contains(n)) {
            let mut ctx = Context::new();
            ctx.func.signature = handler_sig(&self.module, HANDLER_PARAMS);
            let mut fctx = FunctionBuilderContext::new();
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let e = b.create_block();
            b.append_block_params_for_function_params(e);
            b.switch_to_block(e);
            let zero = b.ins().iconst(types::I8, 0);
            b.ins().return_(&[zero]);
            b.seal_all_blocks();
            b.finalize(self.module.target_config());
            self.module.define_function(*id, &mut ctx).map_err(|e| format!("stub {name}: {e:?}"))?;
            self.module.clear_context(&mut ctx);
        }
        Ok(())
    }

    /// Prints one function; returns the `rt` Blocks it named.
    #[allow(clippy::too_many_arguments)]
    fn function(&mut self, host: &Host, prog: &Program, op: &str, name: &str, body: &Tree, c: &Cell, declared: &mut Declared) -> R<Vec<(String, Tree)>> {
        let id = declared.iter().find(|(n, _)| n == name).map(|(_, id)| *id).ok_or("undeclared function")?;
        let mut ctx = Context::new();
        ctx.func.signature = handler_sig(&self.module, HANDLER_PARAMS);
        let mut fctx = FunctionBuilderContext::new();
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let [vm, pc, base] = b.block_params(entry)[..] else { return Err("handler parameters".into()) };
        let slot = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, SLOT_BYTES, SLOT_ALIGN_SHIFT));
        let gate_sig = b.import_signature(handler_sig(&self.module, HANDLER_PARAMS + 1));
        let mut cx = Cx { b, host, prog, op, words: c.words, konst_at: c.konst_at, vm, pc, base, slot, temps: HashMap::new(), proved: Vec::new(), module: &mut self.module, colds: Vec::new(), declared, sigs: HashMap::new(), gate_sig };
        let flow = cx.block(body, false)?;
        if !flow.ends {
            let next = cx.cell_addr(c.words);
            cx.dispatch(next, base);
        }
        let colds = std::mem::take(&mut cx.colds);
        cx.b.seal_all_blocks();
        let target = cx.module.target_config();
        cx.b.finalize(target);
        self.module.define_function(id, &mut ctx).map_err(|e| format!("{name}: {e:?}"))?;
        self.module.clear_context(&mut ctx);
        Ok(colds.into_iter().map(|c| (c.name, c.body)).collect())
    }
}
