//! Direct Lua 5.1 AST lowering onto `quench_runtime::ProgramBuilder`.

mod expr;
mod stat;
mod tables;

use crate::ast::{Function, Var};
use crate::facts::Facts;
use crate::{lex, parse, Error};
use quench_runtime::{FuncId, FunctionBuilder, Local, ProgramBuilder, Reg, ResidualProgram};

pub(super) const ZERO: f64 = 0.0;

/// Dense local variable table indexed by parser `Var::slot`: `(owning depth, frame Local)`.
#[derive(Clone, Default)]
pub(super) struct ScopeTable(Vec<Option<(usize, Local)>>);

impl ScopeTable {
    fn with_slots(slots: usize) -> Self {
        Self(vec![None; slots])
    }

    fn insert(&mut self, slot: u32, binding: (usize, Local)) {
        let idx = slot as usize;
        if idx >= self.0.len() {
            self.0.resize(idx + 1, None);
        }
        self.0[idx] = Some(binding);
    }

    fn get(&self, slot: u32) -> Option<(usize, Local)> {
        self.0.get(slot as usize).copied().flatten()
    }
}

/// Deferred nested Lua function body queued while lowering an enclosing body.
pub(super) struct PendingFn<'a> {
    pub(super) id: FuncId,
    pub(super) parent: Option<FuncId>,
    pub(super) name: Option<String>,
    pub(super) func: &'a Function,
    pub(super) depth: usize,
    pub(super) scope: ScopeTable,
}

/// Shared lowering state across all functions of a Lua chunk.
struct LowerCx<'a, 'b, 'p> {
    builder: &'p mut ProgramBuilder<'b>,
    facts: &'a Facts,
    pending: Vec<PendingFn<'a>>,
}

/// Per-function lowering context borrowing the active `FunctionBuilder`.
pub(super) struct FnCx<'a, 'p, 'b> {
    pub(super) fb: FunctionBuilder<'p, 'b>,
    pub(super) fn_id: FuncId,
    pub(super) depth: usize,
    pub(super) scope: ScopeTable,
    pub(super) facts: &'a Facts,
    pub(super) pending: &'p mut Vec<PendingFn<'a>>,
    pub(super) undef_reg: Reg,
    pub(super) vararg_local: Option<Local>,
    pub(super) break_labels: Vec<quench_runtime::Label>,
}

/// Lexes, parses, analyzes, and compiles Lua source directly to a validated `ResidualProgram`.
pub fn compile_lua(source: &[u8], name: &str) -> Result<ResidualProgram, Error> {
    let tokens = lex::tokenize(source)?;
    let (chunk, slots) = parse::parse_chunk(tokens, source)?;
    let facts = Facts::analyze(&chunk, slots);
    compile_parsed(&chunk, slots, &facts, name)
}

/// Lexes, parses, analyzes, and lowers Lua source into an existing `ProgramBuilder`.
pub(crate) fn compile_lua_into(
    source: &[u8],
    name: &str,
    builder: &mut ProgramBuilder<'_>,
) -> Result<(), Error> {
    let tokens = lex::tokenize(source)?;
    let (chunk, slots) = parse::parse_chunk(tokens, source)?;
    let facts = Facts::analyze(&chunk, slots);
    lower_into(&chunk, slots, &facts, name, builder)
}

/// Lowers an already-parsed and analyzed Lua chunk into a validated `ResidualProgram`.
pub(crate) fn compile_parsed(
    chunk: &Function,
    slots: u32,
    facts: &Facts,
    name: &str,
) -> Result<ResidualProgram, Error> {
    let mut builder = ProgramBuilder::new(name);
    lower_into(chunk, slots, facts, name, &mut builder)?;
    builder.finish().map_err(|msg| Error::new(0, &msg))
}

fn lower_into(
    chunk: &Function,
    slots: u32,
    facts: &Facts,
    name: &str,
    builder: &mut ProgramBuilder<'_>,
) -> Result<(), Error> {
    let mut cx = LowerCx {
        builder,
        facts,
        pending: Vec::new(),
    };
    let root_id = cx.builder.reserve_function();
    cx.pending.push(PendingFn {
        id: root_id,
        parent: None,
        name: Some(name.to_owned()),
        func: chunk,
        depth: 0,
        scope: ScopeTable::with_slots(slots as usize),
    });
    while let Some(job) = cx.pending.pop() {
        lower_one_function(&mut cx, job).map_err(|msg| Error::new(0, &msg))?;
    }
    Ok(())
}

fn lower_one_function<'a>(cx: &mut LowerCx<'a, '_, '_>, mut job: PendingFn<'a>) -> Result<(), String> {
    let param_names: Vec<&str> = job.func.params.iter().map(|v| v.name.as_str()).collect();
    let mut fb = cx.builder.begin_function(
        job.id,
        job.parent,
        job.name.as_deref(),
        &param_names,
        job.func.vararg.then_some("$lua_vararg"),
    );
    for (idx, param) in job.func.params.iter().enumerate() {
        job.scope.insert(param.slot, (job.depth, Local(idx as u16)));
    }
    let vararg_local = job.func.vararg.then_some(Local(param_names.len() as u16));
    let undef_reg = fb.alloc_reg();
    fb.set_undefined_reg(undef_reg);
    let mut fcx = FnCx {
        fb,
        fn_id: job.id,
        depth: job.depth,
        scope: job.scope,
        facts: cx.facts,
        pending: &mut cx.pending,
        undef_reg,
        vararg_local,
        break_labels: Vec::new(),
    };
    init_vararg_compat(&mut fcx, job.func);
    fcx.lower_block(&job.func.body);
    if job.func.body.ret.is_none() {
        fcx.fb.ret(undef_reg);
    }
    fcx.fb.finish()
}

fn init_vararg_compat(fcx: &mut FnCx<'_, '_, '_>, func: &Function) {
    if let Some(compat) = &func.compat_arg {
        let local = fcx.declare_var(&compat.var);
        let reg = fcx.fb.alloc_reg();
        if let Some(va) = fcx.vararg_local {
            fcx.fb.load_local(reg, va);
        } else {
            fcx.fb.make_array(reg, 0);
        }
        fcx.fb.store_local(local, reg, true);
        fcx.fb.free_regs_to(reg);
    }
}

impl<'a, 'p, 'b> FnCx<'a, 'p, 'b> {
    /// Declares a local variable slot in the current function and binds its unique slot id.
    pub(super) fn declare_var(&mut self, var: &Var) -> Local {
        let local = self.fb.declare_local(&var.name);
        self.scope.insert(var.slot, (self.depth, local));
        local
    }

    /// Loads `var` (frame-local, captured upvalue, or nil) into `dst`.
    pub(super) fn load_var(&mut self, var: &Var, dst: Reg) {
        match self.scope.get(var.slot) {
            Some((owner_depth, local)) if owner_depth == self.depth => {
                self.fb.load_local(dst, local);
            }
            Some((owner_depth, local)) => {
                let capture_depth = self.depth - owner_depth - 1;
                self.fb.load_capture(dst, capture_depth, local.0);
            }
            None => self.fb.mov(dst, self.undef_reg),
        }
    }

    /// Stores `val` into `var` (frame-local or captured upvalue).
    pub(super) fn store_var(&mut self, var: &Var, val: Reg, initializing: bool) {
        match self.scope.get(var.slot) {
            Some((owner_depth, local)) if owner_depth == self.depth => {
                self.fb.store_local(local, val, initializing);
            }
            Some((owner_depth, local)) => {
                let capture_depth = self.depth - owner_depth - 1;
                self.fb.store_capture(capture_depth, local.0, val);
            }
            None => {}
        }
    }

    /// Queues a child Lua function for compilation and instantiates its closure into `dst`.
    pub(super) fn emit_closure(&mut self, func: &'a Function, name: Option<String>, dst: Reg) {
        let id = self.fb.reserve_child_function();
        self.pending.push(PendingFn {
            id,
            parent: Some(self.fn_id),
            name,
            func,
            depth: self.depth + 1,
            scope: self.scope.clone(),
        });
        self.fb.make_closure(dst, id);
    }
}

/// Converts raw Lua string literal bytes into a UTF-8 `String` (mapping non-UTF8 bytes via Latin-1).
pub(super) fn lua_bytes_to_string(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}
