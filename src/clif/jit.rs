//! The code unit: each op's Block printed as a function of the `preserve_none` convention
//! (the interpreter's `rust-preserve-none`: `(vm, pc, base) -> Status` in r12, r13, r14, rax),
//! its `rt` Blocks as functions of their own, all compiled in milliseconds. An op whose Block uses what the printer does not handle is left out (its
//! reason reported), so the host keeps its own handler for it.

use crate::hash::FastMap;

use cranelift_codegen::Context;
use cranelift_codegen::ir::{self, AbiParam, types};
use cranelift_codegen::isa::CallConv;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};

use crate::clif::R;
use crate::clif::code::{Arena, FuncId, Sites, Unit};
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
    let (mut jumps, mut konst, mut cached) = (false, false, false);
    prog.leaves(body, &mut |kind, _| match kind {
        "j" => jumps = true,
        "k" => konst = true,
        "s" => cached = true,
        _ => {}
    });
    let (head, site_words) = (host.layout.head, host.layout.site_words);
    let jumps = usize::from(jumps);
    Cell { words: head + jumps + usize::from(konst) + usize::from(cached) * site_words, konst_at: head + jumps }
}

pub fn handler_sig(module: &Unit, params: usize) -> ir::Signature {
    let mut sig = module.make_signature();
    sig.call_conv = CallConv::PreserveNone;
    sig.params = vec![AbiParam::new(types::I64); params];
    sig.returns = vec![AbiParam::new(types::I8)];
    sig
}

pub struct Jit {
    pub(crate) module: Unit,
    pub(crate) ctx: Context,
    pub(crate) fctx: FunctionBuilderContext,
}

pub type Declared = Vec<(String, FuncId)>;

/// One function to print: the handler or cold handler `name` (with `body`) of cell `cell`, which
/// belongs to the op `op`.
pub(crate) struct Piece<'a> {
    pub op: &'a str,
    pub name: &'a str,
    pub body: &'a [Ref],
    pub cell: &'a Cell,
}

/// The target the handlers are compiled for: the host, with the flags the printer relies on.
fn make_isa() -> R<cranelift_codegen::isa::OwnedTargetIsa> {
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
    cranelift_native::builder().map_err(|e| e.to_string())?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())
}

impl Jit {
    /// A unit for the host: its shims are the host's functions, at their addresses.
    pub fn new(host: &Host) -> R<Jit> {
        let shims = host.callees.iter().map(|s| (format!("ql_prim_{}", s.name), s.addr));
        Ok(Jit {
            module: Unit::new(make_isa()?, shims),
            ctx: Context::new(),
            fctx: FunctionBuilderContext::new(),
        })
    }

    /// Prints and compiles the handler of every op and variant the host lists, in its order, and
    /// links them into one block of `mem`: the handlers' addresses, and the shim calls' sites.
    pub fn compile(mut self, host: &Host, prog: &Program, mem: &mut Arena) -> R<(Vec<usize>, Sites)> {
        let mut ids = Vec::new();
        for (name, words) in &host.handlers {
            let body = prog.op(name).ok_or_else(|| format!("no Block for handler {name}"))?;
            ids.push(self.op(host, prog, name, body, *words).map_err(|e| format!("{name}: {e}"))?);
        }
        let linked = self.module.link(mem)?;
        Ok((ids.into_iter().map(|id| linked.addr(id)).collect(), linked.shims))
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
        Ok(self.module.declare(&format!("h_{name}"), &sig))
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
        self.module.define(id, &mut self.ctx).map_err(|e| format!("{name}: {e}"))?;
        if let Some(code) = self.ctx.compiled_code().and_then(|c| c.vcode.as_ref()).filter(|_| shown) {
            eprintln!("{name}:\n{code}");
        }
        self.ctx.clear();
        Ok(colds.into_iter().map(|c| (c.name, c.body)).collect())
    }
}
