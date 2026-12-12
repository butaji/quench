//! Lua 5.4 AST-to-ResidualProgram bytecode compiler.

mod calls;
mod capture_scan;
mod expr;
mod expr_cond;
mod loops;
mod loops_generic;
mod loops_num;
mod loops_num_scan;
mod scope;
mod stmt;
mod stmt_assign;
mod stmt_control;
mod tables;

use crate::ast::{FuncBody, Span};
use crate::parser::parse_chunk;
use capture_scan::FnScan;
use quench_runtime::bytecode::{Emit as _, Operations as _};
use quench_runtime::bytecode::{KeyRule, LocalRegister, ProgramBuilder, Register, ResidualProgram};
pub(crate) use scope::INTERNAL_HELPER_PREFIX;
use scope::{FnState, LabelDef, PendingGoto, VarStorage};

/// The global a chunk loads its `_ENV` from: the realm's global table.
pub const GLOBAL_ENV_NAME: &str = "_G";
const ENV_NAME: &str = "_ENV";
const PARAM_ATOM_NAME: &str = "__qlua_p";

pub(crate) struct Compiler {
    prog: ProgramBuilder,
    fn_stack: Vec<FnState>,
    cur_fn: usize,
    error: Option<String>,
    pub(super) split_for_depth: u32,
    pub(super) cold_for_depth: u32,
}

/// Compiles Lua source bytes into a validated runtime `ResidualProgram`.
pub fn compile_chunk(input: &[u8], source_name: &str) -> Result<ResidualProgram, String> {
    let block = parse_chunk(input)?;
    let scan = capture_scan::scan_block(&block);
    let mut compiler = Compiler::new(source_name);
    compiler.prog.set_source_text(lossless_line_text(input));
    let main_id = compiler.prog.reserve_function();
    let rest = scan.reads_varargs;
    let mut main_fn = FnState::new(main_id, None, u16::from(rest), rest, scan);
    let env_slot = main_fn.declare_slot_var(ENV_NAME.to_owned(), false);
    let tmp = main_fn.alloc_reg();
    let g_atom = compiler.prog.intern(GLOBAL_ENV_NAME);
    let g_site = compiler.prog.next_cache_site();
    main_fn.code.emit_load_name(tmp, g_site, g_atom);
    main_fn
        .code
        .emit_store_local(tmp, 0, 0, u32::from(env_slot));
    main_fn.next_reg = tmp;
    compiler.fn_stack.push(main_fn);
    compiler.cur_fn = 0;

    compiler.compile_chunk_body(&block, None)?;
    compiler.prog.apply_capture_layout();
    compiler.prog.optimize();
    compiler.prog.build_validated()
}

/// Compiles Lua source bytes into a factory returning `(env) -> chunk(...)`.
pub fn compile_chunk_with_custom_env(
    input: &[u8],
    source_name: &str,
) -> Result<ResidualProgram, String> {
    let block = parse_chunk(input)?;
    let scan = capture_scan::scan_block(&block);
    let mut compiler = Compiler::new(source_name);
    compiler.prog.set_source_text(lossless_line_text(input));
    let wrapper_id = compiler.prog.reserve_function();
    let chunk_id = compiler.prog.reserve_function();

    compiler.fn_stack.push(custom_env_wrapper(wrapper_id, chunk_id));
    compiler.fn_stack.push(FnState::new(chunk_id, Some(0), 1, true, scan));
    compiler.cur_fn = 1;

    compiler.compile_chunk_body(&block, Some(wrapper_id))?;
    compiler.fn_stack.pop();
    compiler.cur_fn = 0;
    compiler.finish_current_function(None)?;
    compiler.prog.apply_capture_layout();
    compiler.prog.optimize();
    compiler.prog.build_validated()
}

fn custom_env_wrapper(wrapper_id: u32, chunk_id: u32) -> FnState {
    let mut wrapper_fn = FnState::new(wrapper_id, None, 1, false, FnScan::empty());
    wrapper_fn.scopes[0].vars.push(scope::LocalVar {
        name: ENV_NAME.to_owned(),
        storage: VarStorage::Slot(0),
        is_const: false,
        captured: true,
        safe_int: false,
    });
    let cl_reg = wrapper_fn.alloc_reg();
    wrapper_fn.code.emit_make_closure(cl_reg, chunk_id);
    wrapper_fn.code.emit_return(cl_reg, quench_runtime::bytecode::RETURN_MODE_SINGLE);
    wrapper_fn
}

fn lossless_line_text(input: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(input) {
        return text.to_owned();
    }
    input
        .iter()
        .map(|&b| if b.is_ascii() { char::from(b) } else { ' ' })
        .collect()
}

impl Compiler {
    fn new(source_name: &str) -> Self {
        Self {
            prog: ProgramBuilder::new(KeyRule::TypedValue, source_name),
            fn_stack: Vec::new(),
            cur_fn: 0,
            error: None,
            split_for_depth: 0,
            cold_for_depth: 0,
        }
    }

    fn fn_state(&self) -> &FnState {
        &self.fn_stack[self.cur_fn]
    }

    fn fn_mut(&mut self) -> &mut FnState {
        &mut self.fn_stack[self.cur_fn]
    }

    fn compile_chunk_body(
        &mut self,
        block: &crate::ast::Block,
        parent: Option<u32>,
    ) -> Result<(), String> {
        let terminated = self.compile_block_stmts(&block.stmts);
        self.finish_body_and_return(terminated);
        if let Some(err) = self.error.take() {
            return Err(err);
        }
        self.finish_current_function(parent)
    }

    pub(super) fn compile_closure(&mut self, func: &FuncBody, dst: Register) {
        let fid = self.compile_func_body(func, "anonymous");
        self.fn_mut().code.emit_make_closure(dst, fid);
    }

    pub(super) fn compile_func_body(&mut self, func: &FuncBody, name_hint: &str) -> u32 {
        let id = self.prog.reserve_function();
        self.compile_reserved_func_body(id, func, name_hint);
        id
    }

    pub(super) fn compile_reserved_func_body(&mut self, id: u32, func: &FuncBody, name_hint: &str) {
        let parent_fn_idx = self.cur_fn;
        let parent_fn_id = self.fn_stack[parent_fn_idx].id;
        let scan = capture_scan::scan_block(&func.body);
        let params = func.params.len() as u16 + u16::from(func.variadic);
        let mut child = FnState::new(id, Some(parent_fn_idx), params, func.variadic, scan);
        self.bind_child_params(&mut child, &func.params, !func.variadic);
        let _ = name_hint;
        self.fn_stack.push(child);
        let child_idx = self.fn_stack.len() - 1;
        let prev_idx = self.cur_fn;
        self.cur_fn = child_idx;
        let terminated = self.compile_block_stmts(&func.body.stmts);
        self.finish_body_and_return(terminated);
        if let Err(err) = self.finish_current_function(Some(parent_fn_id))
            && self.error.is_none()
        {
            self.error = Some(err);
        }
        self.fn_stack.pop();
        self.cur_fn = prev_idx;
    }

    fn bind_child_params(&mut self, child: &mut FnState, names: &[String], promote: bool) {
        let promoted_count = if promote {
            names
                .iter()
                .take_while(|name| !child.is_captured(name))
                .count()
        } else {
            0
        };
        if promoted_count > 0 {
            let p_atom = self.prog.intern(PARAM_ATOM_NAME);
            let count = promoted_count as u16;
            child.next_reg = count;
            child.max_reg = count.max(1);
            child.scopes[0].saved_next_reg = count;
            for (slot, pname) in names[..promoted_count].iter().enumerate() {
                let s = slot as u16;
                child.local_registers.push(LocalRegister {
                    local: s,
                    register: s,
                });
                child.local_atoms.push(p_atom);
                child.push_var(pname.clone(), VarStorage::Reg(s), false);
            }
        }
        for (offset, pname) in names[promoted_count..].iter().enumerate() {
            let s = (promoted_count + offset) as u16;
            child.push_var(pname.clone(), VarStorage::Slot(s), false);
        }
    }

    fn finish_body_and_return(&mut self, terminated: bool) {
        self.close_root_scope(terminated);
        if !terminated {
            self.compile_return_stmt(&[], false);
        }
    }

    fn finish_current_function(&mut self, parent_fn_id: Option<u32>) -> Result<(), String> {
        self.resolve_gotos_in_current_fn()?;
        let local_atom = self.prog.intern(PARAM_ATOM_NAME);
        let state = &mut self.fn_stack[self.cur_fn];
        let id = state.id;
        let taken = std::mem::replace(state, FnState::new(id, None, 0, false, FnScan::empty()));
        let mut draft = taken.into_draft(parent_fn_id, local_atom);
        let mut cur_name = None;
        let _ = &mut cur_name;
        draft.name = cur_name;
        self.prog.define_function(id, draft);
        Ok(())
    }

    fn resolve_gotos_in_current_fn(&mut self) -> Result<(), String> {
        let pending = std::mem::take(&mut self.fn_mut().pending_gotos);
        for g in pending {
            let (target_pc, label_close_len) = {
                let label = find_matching_label(&self.fn_stack[self.cur_fn].labels, &g)?;
                if label.active_var_count > g.active_var_count && label.scope_path == g.scope_path {
                    return Err(goto_local_err(g.span, &g.name));
                }
                (label.pc, label.close_slots_len)
            };
            let close_count = g.close_slots_at_goto.len().saturating_sub(label_close_len);
            if close_count == 0 {
                self.fn_mut().code.patch_jump(g.jump_pc, target_pc as usize);
            } else {
                let tramp_pc = self.fn_mut().code.pc();
                self.emit_close_list(&g.close_slots_at_goto[..close_count]);
                self.fn_mut().code.jump(target_pc as usize);
                self.fn_mut().code.patch_jump(g.jump_pc, tramp_pc);
            }
        }
        Ok(())
    }
}

fn find_matching_label<'a>(
    labels: &'a [(String, LabelDef)],
    g: &PendingGoto,
) -> Result<&'a LabelDef, String> {
    let mut best: Option<&LabelDef> = None;
    for (name, def) in labels {
        if name != &g.name {
            continue;
        }
        if g.scope_path.starts_with(&def.scope_path) {
            let deeper = best.is_none_or(|b| def.scope_path.len() > b.scope_path.len());
            if deeper {
                best = Some(def);
            }
        }
    }
    best.ok_or_else(|| {
        format!(
            "{}:{}: no visible label '{}'",
            g.span.line, g.span.col, g.name
        )
    })
}

fn goto_local_err(span: Span, name: &str) -> String {
    format!(
        "{}:{}: <goto {name}> jumps into scope of local",
        span.line, span.col
    )
}
