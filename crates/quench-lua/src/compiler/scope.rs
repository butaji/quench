//! Lexical scopes, upvalues, loops, goto/label resolution, and bytecode emission state.

use crate::ast::Span;
use quench_runtime::bytecode::{
    Atom, EnvironmentClone, EnvironmentClones, FunctionDraft, Handler, Instr, ProgramBuilder,
    Register, ThrownValueSlot, WideInstruction,
};

/// Unique prefix for hidden VM helper bindings omitted during global table iteration.
pub(crate) const INTERNAL_HELPER_PREFIX: &str = "\0__qlua_";
pub(super) const HELPER_RET: &str = "\0__qlua_ret";
pub(super) const HELPER_RET_TAIL: &str = "\0__qlua_ret_tail";
pub(super) const HELPER_RET_SPREAD: &str = "\0__qlua_ret_spread";
pub(super) const HELPER_TAKE_EXTRA: &str = "\0__qlua_take_extra";
pub(super) const HELPER_PACK_TAIL: &str = "\0__qlua_pack_tail";
pub(super) const HELPER_PACK_SPREAD: &str = "\0__qlua_pack_spread";
pub(super) const HELPER_APPEND_TAIL: &str = "\0__qlua_append_tail";
pub(super) const HELPER_APPEND_SPREAD: &str = "\0__qlua_append_spread";
pub(super) const HELPER_FOR_PREP_CHECK: &str = "\0__qlua_for_prep";
pub(super) const HELPER_CLOSE_VAR: &str = "\0__qlua_close_var";
pub(super) const HELPER_NAMES: [&str; 10] = [
    HELPER_RET,
    HELPER_RET_TAIL,
    HELPER_RET_SPREAD,
    HELPER_TAKE_EXTRA,
    HELPER_PACK_TAIL,
    HELPER_PACK_SPREAD,
    HELPER_APPEND_TAIL,
    HELPER_APPEND_SPREAD,
    HELPER_FOR_PREP_CHECK,
    HELPER_CLOSE_VAR,
];

#[derive(Clone, Debug)]
pub(super) struct LocalVar {
    pub(super) name: String,
    pub(super) slot: u16,
    pub(super) is_const: bool,
    pub(super) is_known_fn: Option<u32>,
    pub(super) captured: bool,
    pub(super) reassigned: bool,
}

#[derive(Clone, Debug)]
pub(super) struct LexScope {
    pub(super) block_id: u32,
    pub(super) vars: Vec<LocalVar>,
    pub(super) close_slots: Vec<u16>,
    pub(super) close_try_starts: Vec<u32>,
    pub(super) loop_scope: bool,
}

#[derive(Clone, Debug)]
pub(super) struct LoopFrame {
    pub(super) scope_depth: usize,
    pub(super) break_jumps: Vec<usize>,
}

#[derive(Clone, Debug)]
pub(super) struct LabelDef {
    pub(super) pc: u32,
    pub(super) scope_path: Vec<u32>,
    pub(super) active_var_count: usize,
    pub(super) close_slots_len: usize,
}

#[derive(Clone, Debug)]
pub(super) struct PendingGoto {
    pub(super) jump_pc: usize,
    pub(super) name: String,
    pub(super) scope_path: Vec<u32>,
    pub(super) active_var_count: usize,
    pub(super) close_slots_at_goto: Vec<u16>,
    pub(super) span: Span,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum VarLookup {
    Local {
        slot: u16,
        is_const: bool,
    },
    Capture {
        depth: u16,
        slot: u16,
        is_const: bool,
    },
    EnvLocal {
        slot: u16,
        atom: Atom,
    },
    EnvCapture {
        depth: u16,
        slot: u16,
        atom: Atom,
    },
}

pub(super) struct FnState {
    pub(super) id: u32,
    pub(super) parent_idx: Option<usize>,
    pub(super) params: u16,
    pub(super) rest: bool,
    pub(super) rest_slot: Option<u16>,
    pub(super) locals: u16,
    pub(super) next_reg: Register,
    pub(super) max_reg: Register,
    pub(super) next_block_id: u32,
    pub(super) scopes: Vec<LexScope>,
    pub(super) loops: Vec<LoopFrame>,
    pub(super) labels: Vec<(String, LabelDef)>,
    pub(super) pending_gotos: Vec<PendingGoto>,
    pub(super) handlers: Vec<Handler>,
    pub(super) source_offsets: Vec<(u32, u32)>,
    pub(super) env_owned_slots: Vec<u16>,
    pub(super) env_clones: Vec<EnvironmentClone>,
    pub(super) code: Vec<Instr>,
    pub(super) wide: Vec<WideInstruction>,
    pub(super) helper_atoms: [Option<Atom>; HELPER_NAMES.len()],
}

impl FnState {
    pub(super) fn new(id: u32, parent_idx: Option<usize>, params: u16, rest: bool) -> Self {
        let rest_slot = rest.then(|| params.saturating_sub(1));
        Self {
            id,
            parent_idx,
            params,
            rest,
            rest_slot,
            locals: params,
            next_reg: 0,
            max_reg: 1,
            next_block_id: 1,
            scopes: vec![LexScope {
                block_id: 0,
                vars: Vec::new(),
                close_slots: Vec::new(),
                close_try_starts: Vec::new(),
                loop_scope: false,
            }],
            loops: Vec::new(),
            labels: Vec::new(),
            pending_gotos: Vec::new(),
            handlers: Vec::new(),
            source_offsets: Vec::new(),
            env_owned_slots: Vec::new(),
            env_clones: Vec::new(),
            code: Vec::new(),
            wide: Vec::new(),
            helper_atoms: [None; HELPER_NAMES.len()],
        }
    }

    pub(super) fn alloc_reg(&mut self) -> Register {
        let r = self.next_reg;
        self.next_reg += 1;
        if self.next_reg > self.max_reg {
            self.max_reg = self.next_reg;
        }
        r
    }

    pub(super) fn alloc_regs(&mut self, count: u16) -> Register {
        let base = self.next_reg;
        self.next_reg += count;
        if self.next_reg > self.max_reg {
            self.max_reg = self.next_reg;
        }
        base
    }

    pub(super) fn alloc_local(&mut self) -> u16 {
        let slot = self.locals;
        self.locals += 1;
        slot
    }

    pub(super) fn push_scope(&mut self, loop_scope: bool) {
        let block_id = self.next_block_id;
        self.next_block_id += 1;
        self.scopes.push(LexScope {
            block_id,
            vars: Vec::new(),
            close_slots: Vec::new(),
            close_try_starts: Vec::new(),
            loop_scope,
        });
    }

    pub(super) fn scope_path(&self) -> Vec<u32> {
        self.scopes.iter().map(|s| s.block_id).collect()
    }

    pub(super) fn active_var_count(&self) -> usize {
        self.scopes.iter().map(|s| s.vars.len()).sum()
    }

    pub(super) fn close_slots_above(&self, base_depth: usize) -> Vec<u16> {
        self.scopes[base_depth..]
            .iter()
            .flat_map(|s| s.close_slots.iter().copied())
            .rev()
            .collect()
    }

    pub(super) fn declare_var(
        &mut self,
        name: String,
        is_const: bool,
        known_fn: Option<u32>,
    ) -> u16 {
        let slot = self.alloc_local();
        let top = self.scopes.last_mut().expect("at least one scope");
        if top.loop_scope && !self.env_owned_slots.contains(&slot) {
            self.env_owned_slots.push(slot);
        }
        top.vars.push(LocalVar {
            name,
            slot,
            is_const,
            is_known_fn: known_fn,
            captured: false,
            reassigned: false,
        });
        slot
    }

    pub(super) fn mark_close_slot(&mut self, slot: u16) {
        let pc = self.code.len() as u32;
        let top = self.scopes.last_mut().expect("at least one scope");
        top.close_slots.push(slot);
        top.close_try_starts.push(pc);
    }

    pub(super) fn record_pc_offset(&mut self, pc: usize, offset: u32) {
        let pc = pc as u32;
        match self.source_offsets.last_mut() {
            Some(last) if last.0 == pc => last.1 = offset,
            Some(last) if last.0 > pc => {}
            _ => self.source_offsets.push((pc, offset)),
        }
    }

    pub(super) fn emit(&mut self, op: quench_runtime::bytecode::Op, a: u16, b: u16, c: u16, imm: u32) -> usize {
        let pc = self.code.len();
        match Instr::try_new(op, a, b, c, imm) {
            Some(ins) => self.code.push(ins),
            None => {
                let wide_idx = self.wide.len();
                self.wide.push(WideInstruction::new(op, a, b, c, imm));
                self.code.push(Instr::wide(wide_idx).expect("wide index fits"));
            }
        }
        pc
    }

    pub(super) fn current_pc(&self) -> u32 {
        self.code.len() as u32
    }

    pub(super) fn patch_jump(&mut self, jump_pc: usize, target: u32) {
        let packed = self.code[jump_pc];
        if packed.is_wide() {
            let wid = packed.wide_index();
            let old = self.wide[wid];
            self.wide[wid] = WideInstruction::new(old.op(), old.a(), old.b(), old.c(), target);
            return;
        }
        let old = packed.as_wide();
        if let Some(updated) = Instr::try_new(old.op(), old.a(), old.b(), old.c(), target) {
            self.code[jump_pc] = updated;
        } else {
            let wid = self.wide.len();
            self.wide
                .push(WideInstruction::new(old.op(), old.a(), old.b(), old.c(), target));
            self.code[jump_pc] = Instr::wide(wid).expect("wide index fits");
        }
    }

    pub(super) fn record_loop_clone(&mut self, scope_idx: usize) -> Option<u32> {
        let fresh: Vec<u16> = self.scopes[scope_idx]
            .vars
            .iter()
            .filter(|v| v.captured)
            .map(|v| v.slot)
            .collect();
        if fresh.is_empty() {
            return None;
        }
        let mut kept = Vec::new();
        for s in &self.scopes[..scope_idx] {
            if s.loop_scope {
                for v in &s.vars {
                    if v.captured && self.env_owned_slots.contains(&v.slot) {
                        kept.push(v.slot);
                    }
                }
            }
        }
        for &slot in &fresh {
            if !self.env_owned_slots.contains(&slot) {
                self.env_owned_slots.push(slot);
            }
        }
        let plan_idx = self.env_clones.len() as u32;
        self.env_clones.push(EnvironmentClone { fresh, kept });
        Some(plan_idx)
    }

    pub(super) fn into_draft(mut self, parent_fn_id: Option<u32>) -> FunctionDraft {
        self.env_owned_slots.sort_unstable();
        let clones = EnvironmentClones::new(self.env_owned_slots, self.env_clones);
        FunctionDraft {
            parent: parent_fn_id,
            name: None,
            params: self.params,
            locals: self.locals,
            registers: self.max_reg.max(1),
            rest: self.rest,
            strict: true,
            parameter_atoms: Vec::new(),
            local_atoms: Vec::new(),
            environment_atoms: Vec::new(),
            selective_capture_slots: None,
            environment_clones: clones,
            handlers: self.handlers,
            source_offsets: self.source_offsets,
            code: self.code,
            wide: self.wide,
        }
    }

    pub(super) fn push_catch_handler(
        &mut self,
        start: u32,
        end: u32,
        target: u32,
        err_reg: Register,
    ) {
        self.handlers.push(Handler {
            start,
            end,
            target,
            slot: Some(ThrownValueSlot::Register(err_reg)),
            return_target: None,
            return_slot: None,
            with_depth: 0,
        });
    }
}

pub(super) fn resolve_var(
    fn_stack: &mut [FnState],
    fn_idx: usize,
    name: &str,
    mark_write: bool,
    prog: &mut ProgramBuilder,
) -> VarLookup {
    if let Some(found) = find_in_fn(&mut fn_stack[fn_idx], name, mark_write, false) {
        return VarLookup::Local {
            slot: found.0,
            is_const: found.1,
        };
    }
    if let Some((depth, slot, is_const)) = walk_enclosing(fn_stack, fn_idx, name, mark_write) {
        return VarLookup::Capture {
            depth,
            slot,
            is_const,
        };
    }
    let atom = prog.intern(name);
    if let Some((slot, _, _)) = find_in_fn(&mut fn_stack[fn_idx], "_ENV", false, false) {
        return VarLookup::EnvLocal { slot, atom };
    }
    let (depth, slot, _) = walk_enclosing(fn_stack, fn_idx, "_ENV", false)
        .expect("chunk root always binds _ENV");
    VarLookup::EnvCapture { depth, slot, atom }
}

fn find_in_fn(
    state: &mut FnState,
    name: &str,
    mark_write: bool,
    mark_captured: bool,
) -> Option<(u16, bool, Option<u32>)> {
    for scope in state.scopes.iter_mut().rev() {
        for var in scope.vars.iter_mut().rev() {
            if var.name == name {
                if mark_write {
                    var.reassigned = true;
                    var.is_known_fn = None;
                }
                if mark_captured {
                    var.captured = true;
                    var.is_known_fn = None;
                }
                let known = if var.captured || var.reassigned {
                    None
                } else {
                    var.is_known_fn
                };
                return Some((var.slot, var.is_const, known));
            }
        }
    }
    None
}

fn walk_enclosing(
    fn_stack: &mut [FnState],
    mut fn_idx: usize,
    name: &str,
    mark_write: bool,
) -> Option<(u16, u16, bool)> {
    let mut depth = 0_u16;
    while let Some(parent_idx) = fn_stack[fn_idx].parent_idx {
        if let Some((slot, is_const, _)) = find_in_fn(&mut fn_stack[parent_idx], name, mark_write, true)
        {
            return Some((depth, slot, is_const));
        }
        fn_idx = parent_idx;
        depth += 1;
    }
    None
}

pub(super) fn resolve_known_sibling_callee(
    fn_stack: &[FnState],
    fn_idx: usize,
    name: &str,
) -> Option<u32> {
    if fn_stack[fn_idx]
        .scopes
        .iter()
        .any(|s| s.vars.iter().any(|v| v.name == name))
    {
        return None;
    }
    let parent_idx = fn_stack[fn_idx].parent_idx?;
    for scope in fn_stack[parent_idx].scopes.iter().rev() {
        for var in scope.vars.iter().rev() {
            if var.name == name {
                return (!var.reassigned).then_some(var.is_known_fn).flatten();
            }
        }
    }
    None
}
