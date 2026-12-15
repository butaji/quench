//! Lexical scopes, upvalues, loops, goto/label resolution, and bytecode emission state.

use super::ENV_NAME;
use super::capture_scan::FnScan;
use crate::ast::Span;
use quench_runtime::bytecode::{
    Atom, CodeBuffer, EnvironmentClone, EnvironmentClones, FunctionDraft, Handler, LocalRegister,
    Pc, ProgramBuilder, Register, ThrownValueSlot,
};
use rustc_hash::FxHashSet;

/// Unique prefix for hidden VM helper bindings omitted during global table iteration.
pub(crate) const INTERNAL_HELPER_PREFIX: &str = "\0host:qlua_";
/// A VM helper the compiled code calls through a hidden binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Helper {
    Ret,
    RetTail,
    RetSpread,
    TakeExtra,
    TakeExtra1,
    PackTail,
    PackSpread,
    AppendTail,
    AppendSpread,
}

impl Helper {
    /// Every helper, in declaration order.
    pub(crate) const ALL: [Self; 9] = [
        Self::Ret,
        Self::RetTail,
        Self::RetSpread,
        Self::TakeExtra,
        Self::TakeExtra1,
        Self::PackTail,
        Self::PackSpread,
        Self::AppendTail,
        Self::AppendSpread,
    ];

    /// The hidden binding name the helper is stored under.
    pub(crate) const fn binding(self) -> &'static str {
        match self {
            Self::Ret => "\0host:qlua_ret",
            Self::RetTail => "\0host:qlua_ret_tail",
            Self::RetSpread => "\0host:qlua_ret_spread",
            Self::TakeExtra => "\0host:qlua_take_extra",
            Self::TakeExtra1 => "\0host:qlua_take_extra1",
            Self::PackTail => "\0host:qlua_pack_tail",
            Self::PackSpread => "\0host:qlua_pack_spread",
            Self::AppendTail => "\0host:qlua_append_tail",
            Self::AppendSpread => "\0host:qlua_append_spread",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum VarStorage {
    Slot(u16),
    Reg(Register),
}

#[derive(Clone, Debug)]
pub(super) struct LocalVar {
    pub(super) name: String,
    pub(super) storage: VarStorage,
    pub(super) is_const: bool,
    pub(super) captured: bool,
}

/// Whether a lexical scope is a loop body, whose variables each iteration gets its own copy of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScopeKind {
    Block,
    Loop,
}

#[derive(Clone, Debug)]
pub(super) struct LexScope {
    pub(super) block_id: u32,
    pub(super) vars: Vec<LocalVar>,
    pub(super) close_slots: Vec<u16>,
    pub(super) close_try_starts: Vec<u32>,
    pub(super) kind: ScopeKind,
    pub(super) saved_next_reg: Register,
}

impl LexScope {
    /// The receiver follows the promoted parameters, outside all temporary windows.
    fn root(params: u16, rest: bool, scan: &FnScan) -> Self {
        let promoted = if rest || scan.makes_closure {
            0
        } else {
            params
        };
        Self {
            block_id: 0,
            vars: Vec::new(),
            close_slots: Vec::new(),
            close_try_starts: Vec::new(),
            kind: ScopeKind::Block,
            saved_next_reg: Register::from_raw(promoted + 1),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct LoopFrame {
    /// A bounded numeric counter, live only within this loop's lexical scope.
    pub(super) counter: Option<(Register, quench_runtime::typed_ir::IntRange)>,
    pub(super) scope_depth: usize,
    pub(super) break_jumps: Vec<Pc>,
}

#[derive(Clone, Debug)]
pub(super) struct LabelDef {
    pub(super) pc: Pc,
    pub(super) scope_path: Vec<u32>,
    pub(super) active_var_count: usize,
    pub(super) close_slots_len: usize,
}

#[derive(Clone, Debug)]
pub(super) struct PendingGoto {
    pub(super) jump_pc: Pc,
    pub(super) name: String,
    pub(super) scope_path: Vec<u32>,
    pub(super) active_var_count: usize,
    pub(super) close_slots_at_goto: Vec<u16>,
    pub(super) span: Span,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum VarLookup {
    Reg {
        reg: Register,
        is_const: bool,
    },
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
    max_reg: Register,
    undefined_register: Option<Register>,
    pub(super) next_block_id: u32,
    pub(super) scopes: Vec<LexScope>,
    pub(super) loops: Vec<LoopFrame>,
    pub(super) labels: Vec<(String, LabelDef)>,
    pub(super) pending_gotos: Vec<PendingGoto>,
    pub(super) handlers: Vec<Handler>,
    pub(super) source_offsets: Vec<(u32, u32)>,
    pub(super) env_owned_slots: Vec<u16>,
    pub(super) env_clones: Vec<EnvironmentClone>,
    pub(super) code: CodeBuffer,
    pub(super) helper_atoms: [Option<Atom>; Helper::ALL.len()],
    pub(super) captured_names: FxHashSet<String>,
    pub(super) has_gotos: bool,
    pub(super) local_registers: Vec<LocalRegister>,
    pub(super) local_atoms: Vec<Atom>,
}

impl FnState {
    pub(super) fn new(
        id: u32,
        parent_idx: Option<usize>,
        params: u16,
        rest: bool,
        scan: FnScan,
    ) -> Self {
        let root = LexScope::root(params, rest, &scan);
        let rest_slot = rest.then(|| params.saturating_sub(1));
        Self {
            id,
            parent_idx,
            params,
            rest,
            rest_slot,
            locals: params,
            next_reg: root.saved_next_reg,
            undefined_register: None,
            max_reg: root.saved_next_reg,
            next_block_id: 1,
            scopes: vec![root],
            loops: Vec::new(),
            labels: Vec::new(),
            pending_gotos: Vec::new(),
            handlers: Vec::new(),
            source_offsets: Vec::new(),
            env_owned_slots: Vec::new(),
            env_clones: Vec::new(),
            code: CodeBuffer::default(),
            helper_atoms: [None; Helper::ALL.len()],
            captured_names: scan.captured,
            has_gotos: scan.has_gotos,
            local_registers: Vec::new(),
            local_atoms: Vec::new(),
        }
    }

    pub(super) fn is_captured(&self, name: &str) -> bool {
        name == ENV_NAME || self.captured_names.contains(name)
    }

    pub(super) fn promoted_parameters(&self) -> Register {
        Register::from_raw(self.scopes[0].saved_next_reg.raw() - 1)
    }

    /// Only functions that use the receiver ask frame entry to initialize it.
    pub(super) fn undefined_register(&mut self) -> Register {
        let receiver = self.promoted_parameters();
        self.undefined_register = Some(receiver);
        receiver
    }

    pub(super) fn alloc_reg(&mut self) -> Register {
        self.alloc_regs(1)
    }

    pub(super) fn alloc_regs(&mut self, count: u16) -> Register {
        let base = self.next_reg;
        self.next_reg = self.next_reg.offset(count);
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

    pub(super) fn alloc_var_storage(&mut self, name: &str, force_slot: bool) -> VarStorage {
        if force_slot || self.is_captured(name) {
            VarStorage::Slot(self.alloc_local())
        } else {
            VarStorage::Reg(self.alloc_reg())
        }
    }

    pub(super) fn push_scope(&mut self, kind: ScopeKind) {
        let block_id = self.next_block_id;
        self.next_block_id += 1;
        self.scopes.push(LexScope {
            block_id,
            vars: Vec::new(),
            close_slots: Vec::new(),
            close_try_starts: Vec::new(),
            kind,
            saved_next_reg: self.next_reg,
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

    pub(super) fn push_var(&mut self, name: String, storage: VarStorage, is_const: bool) {
        let top = self.scopes.last_mut().expect("at least one scope");
        if top.kind == ScopeKind::Loop
            && let VarStorage::Slot(slot) = storage
            && !self.env_owned_slots.contains(&slot)
        {
            self.env_owned_slots.push(slot);
        }
        top.vars.push(LocalVar {
            name,
            storage,
            is_const,
            captured: false,
        });
    }

    pub(super) fn declare_slot_var(&mut self, name: String, is_const: bool) -> u16 {
        let slot = self.alloc_local();
        self.push_var(name, VarStorage::Slot(slot), is_const);
        slot
    }

    pub(super) fn mark_close_slot(&mut self, slot: u16) {
        let pc = usize::from(self.code.pc()) as u32;
        let top = self.scopes.last_mut().expect("at least one scope");
        top.close_slots.push(slot);
        top.close_try_starts.push(pc);
    }

    pub(super) fn record_pc_offset(&mut self, pc: Pc, offset: u32) {
        let pc = usize::from(pc) as u32;
        match self.source_offsets.last_mut() {
            Some(last) if last.0 == pc => last.1 = offset,
            Some(last) if last.0 > pc => {}
            _ => self.source_offsets.push((pc, offset)),
        }
    }

    fn collect_kept_loop_slots(&self, scope_idx: usize) -> Vec<u16> {
        self.scopes[..scope_idx]
            .iter()
            .filter(|s| s.kind == ScopeKind::Loop)
            .flat_map(|s| s.vars.iter())
            .filter_map(|v| match v.storage {
                VarStorage::Slot(slot) if v.captured && self.env_owned_slots.contains(&slot) => {
                    Some(slot)
                }
                VarStorage::Slot(_) | VarStorage::Reg(_) => None,
            })
            .collect()
    }

    pub(super) fn record_loop_clone(&mut self, scope_idx: usize) -> Option<u32> {
        let fresh: Vec<u16> = self.scopes[scope_idx]
            .vars
            .iter()
            .filter_map(|v| match v.storage {
                VarStorage::Slot(slot) if v.captured => Some(slot),
                VarStorage::Slot(_) | VarStorage::Reg(_) => None,
            })
            .collect();
        if fresh.is_empty() {
            return None;
        }
        let kept = self.collect_kept_loop_slots(scope_idx);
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
        let (code, wide) = self.code.into_parts();
        FunctionDraft {
            parent: parent_fn_id,
            name: None,
            params: self.params,
            locals: self.locals,
            registers: self.max_reg.raw(),
            undefined_register: self.undefined_register,
            rest: self.rest,
            strict: true,
            parameter_atoms: Vec::new(),
            local_atoms: self.local_atoms,
            local_registers: self.local_registers,
            environment_atoms: Vec::new(),
            selective_capture_slots: None,
            environment_clones: clones,
            handlers: self.handlers,
            source_offsets: self.source_offsets,
            code,
            wide,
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
    name: &str,
    prog: &mut ProgramBuilder,
) -> VarLookup {
    let fn_idx = fn_stack.len() - 1;
    if let Some((storage, is_const)) = find_in_fn(&mut fn_stack[fn_idx], name, false) {
        return match storage {
            VarStorage::Reg(reg) => VarLookup::Reg { reg, is_const },
            VarStorage::Slot(slot) => VarLookup::Local { slot, is_const },
        };
    }
    if let Some((depth, slot, is_const)) = walk_enclosing(fn_stack, fn_idx, name) {
        return VarLookup::Capture {
            depth,
            slot,
            is_const,
        };
    }
    let atom = prog.intern(name);
    if let Some((VarStorage::Slot(slot), _)) = find_in_fn(&mut fn_stack[fn_idx], ENV_NAME, false) {
        return VarLookup::EnvLocal { slot, atom };
    }
    let (depth, slot, _) =
        walk_enclosing(fn_stack, fn_idx, ENV_NAME).expect("chunk root always binds _ENV");
    VarLookup::EnvCapture { depth, slot, atom }
}

fn find_in_fn(state: &mut FnState, name: &str, mark_captured: bool) -> Option<(VarStorage, bool)> {
    for scope in state.scopes.iter_mut().rev() {
        for var in scope.vars.iter_mut().rev() {
            if var.name == name {
                if mark_captured {
                    var.captured = true;
                }
                return Some((var.storage, var.is_const));
            }
        }
    }
    None
}

fn walk_enclosing(
    fn_stack: &mut [FnState],
    mut fn_idx: usize,
    name: &str,
) -> Option<(u16, u16, bool)> {
    let mut depth = 0_u16;
    while let Some(parent_idx) = fn_stack[fn_idx].parent_idx {
        if let Some((storage, is_const)) = find_in_fn(&mut fn_stack[parent_idx], name, true) {
            let VarStorage::Slot(slot) = storage else {
                unreachable!("captured variable '{name}' must live in Slot");
            };
            return Some((depth, slot, is_const));
        }
        fn_idx = parent_idx;
        depth += 1;
    }
    None
}
