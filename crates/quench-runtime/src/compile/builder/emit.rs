//! Instruction, label, and table emission for [`FunctionBuilder`].

use super::*;
use crate::bytecode::{FieldBase, ImmediateLayout, ObjectSite, SHARED_UNCACHED_SITE, ThrownValueSlot};
use oxc_ast::ast::UpdateOperator;
use smallvec::SmallVec;

const MAKE_OBJECT2_LEN: usize = 2;

impl<'p, 'a> FunctionBuilder<'p, 'a> {
    /// Allocates a fresh temporary register.
    pub fn alloc_reg(&mut self) -> Reg {
        let reg = self.next_reg;
        self.next_reg += 1;
        self.high_water_reg = self.high_water_reg.max(self.next_reg);
        reg
    }

    /// Allocates `count` contiguous registers and returns the base register.
    pub fn alloc_reg_window(&mut self, count: u16) -> Reg {
        let base = self.next_reg;
        self.next_reg += count;
        self.high_water_reg = self.high_water_reg.max(self.next_reg);
        base
    }

    /// Releases temporary registers down to `mark`.
    pub fn free_regs_to(&mut self, mark: Reg) {
        self.next_reg = mark;
    }

    /// Current register watermark for stack-like temporary management.
    pub fn reg_mark(&self) -> Reg {
        self.next_reg
    }

    /// Declares a frame-local slot and returns its handle.
    pub fn declare_local(&mut self, name: &str) -> Local {
        let slot = self.local_atoms.len() as u16;
        let atom = self.program.intern_safe_local_atom(name);
        self.local_atoms.push(atom);
        Local(slot)
    }

    /// Marks `slot` as an immutable function declaration binding.
    pub fn mark_declared_function(&mut self, slot: Local) {
        self.declared_functions.push(slot.0);
    }

    /// Designates `reg` as this function's constant `undefined` register.
    pub fn set_undefined_reg(&mut self, reg: Reg) {
        self.undefined_register = Some(reg);
    }

    /// Allocates an unbound jump label.
    pub fn new_label(&mut self) -> Label {
        let id = self.labels.len() as u32;
        self.labels.push(None);
        Label(id)
    }

    /// Reserves a child function slot inside the parent [`ProgramBuilder`].
    pub fn reserve_child_function(&mut self) -> FuncId {
        self.program.reserve_function()
    }

    /// Binds `label` to the next instruction index.
    pub fn bind_label(&mut self, label: Label) {
        let pc = self.code.len() as u32;
        self.labels[label.0 as usize] = Some(pc);
    }

    /// Current code offset (useful for loop/block diagnostics).
    pub fn code_len(&self) -> usize {
        self.code.len()
    }

    /// Emits an unconditional jump to `target`.
    pub fn jump(&mut self, target: Label) {
        let pc = self.emit_raw(Op::Jump, 0, 0, 0, 0);
        self.jump_patches.push(JumpPatch { pc, label: target });
    }

    /// Emits a conditional jump taken when `cond` is falsy.
    pub fn jump_if_false(&mut self, cond: Reg, target: Label) {
        let pc = self.emit_raw(Op::JumpFalse, cond, 0, 0, 0);
        self.jump_patches.push(JumpPatch { pc, label: target });
    }

    /// Emits a conditional jump taken when `cond` is truthy.
    pub fn jump_if_true(&mut self, cond: Reg, target: Label) {
        let pc = self.emit_raw(Op::JumpTrue, cond, 0, 0, 0);
        self.jump_patches.push(JumpPatch { pc, label: target });
    }

    /// Emits `Op::JumpBinaryFalse` comparing `lhs` and `rhs` with `op`.
    pub fn jump_compare_false(&mut self, op: IrBinOp, lhs: Reg, rhs: Reg, target: Label) {
        let pc = self.emit_raw(Op::JumpBinaryFalse, op.to_ast() as u16, lhs, rhs, 0);
        self.jump_patches.push(JumpPatch { pc, label: target });
    }

    /// Emits `Op::Return`.
    pub fn ret(&mut self, value: Reg) {
        self.emit_raw(Op::Return, value, 0, 0, 0);
    }

    /// Emits `Op::Throw`.
    pub fn throw(&mut self, error: Reg) {
        self.emit_raw(Op::Throw, error, 0, 0, 0);
    }

    /// Registers an exception handler covering `[start, end)` jumping to `target`.
    pub fn add_handler(&mut self, start: Label, end: Label, target: Label, catch_local: Option<Local>) {
        self.handler_patches.push(HandlerPatch {
            start,
            end,
            target,
            catch_local,
        });
    }

    /// Loads `constant` into `dst`.
    pub fn load_const(&mut self, dst: Reg, constant: IrConst) {
        let index = self.program.constant(constant);
        self.emit_raw(Op::LoadConst, dst, 0, 0, index);
    }

    /// Moves `src` into `dst`.
    pub fn mov(&mut self, dst: Reg, src: Reg) {
        if dst != src {
            self.emit_raw(Op::Move, dst, src, 0, 0);
        }
    }

    /// Loads frame local `slot` into `dst`.
    pub fn load_local(&mut self, dst: Reg, slot: Local) {
        self.emit_raw(Op::LoadLocal, dst, 0, 0, u32::from(slot.0));
    }

    /// Stores `val` into frame local `slot`.
    pub fn store_local(&mut self, slot: Local, val: Reg, initializing: bool) {
        self.emit_raw(Op::StoreLocal, val, 0, u16::from(initializing), u32::from(slot.0));
    }

    /// Loads captured slot `(depth, slot)` into `dst`.
    pub fn load_capture(&mut self, dst: Reg, depth: usize, slot: u16) {
        let imm = ImmediateLayout::capture_immediate(depth, slot);
        self.emit_raw(Op::LoadCapture, dst, 0, 0, imm);
    }

    /// Stores `val` into captured slot `(depth, slot)`.
    pub fn store_capture(&mut self, depth: usize, slot: u16, val: Reg) {
        let imm = ImmediateLayout::capture_immediate(depth, slot);
        self.emit_raw(Op::StoreCapture, val, 0, 0, imm);
    }

    /// Resolves global binding `name` into `dst`.
    pub fn load_global(&mut self, dst: Reg, name: &str) {
        let atom = self.program.atom(name);
        let cache = self.program.name_shared_site(false, atom);
        self.emit_raw(Op::LoadName, dst, 0, cache, atom);
    }

    /// Stores `val` into global binding `name`.
    pub fn store_global(&mut self, name: &str, val: Reg) {
        let atom = self.program.atom(name);
        let cache = self.program.name_shared_site(true, atom);
        self.emit_raw(Op::StoreName, val, 0, cache, atom);
    }

    /// Emits `Op::Binary`.
    pub fn binary(&mut self, dst: Reg, op: IrBinOp, lhs: Reg, rhs: Reg) {
        self.emit_raw(Op::Binary, dst, lhs, rhs, op.to_ast() as u32);
    }

    /// Emits `Op::Unary`.
    pub fn unary(&mut self, dst: Reg, op: IrUnOp, src: Reg) {
        self.emit_raw(Op::Unary, dst, src, 0, op.to_ast() as u32);
    }

    /// Emits `Op::IncDec` on `src`, storing into `dst`.
    pub fn inc_dec(&mut self, dst: Reg, src: Reg, decrement: bool) {
        let op = if decrement {
            UpdateOperator::Decrement
        } else {
            UpdateOperator::Increment
        };
        self.emit_raw(Op::IncDec, dst, src, 0, u32::from(op as u8));
    }

    /// Concatenates `count` contiguous registers from `base` into `dst`.
    pub fn string_concat(&mut self, dst: Reg, base: Reg, count: u16) {
        self.emit_raw(Op::StringConcat, dst, base, count, 0);
    }

    /// Allocates an array of initial length `len` into `dst`.
    pub fn make_array(&mut self, dst: Reg, len: u32) {
        self.emit_raw(Op::MakeArray, dst, 0, 0, len);
    }

    /// Allocates an array initialized from a constant slice into `dst`.
    pub fn make_const_array(&mut self, dst: Reg, values: &[IrConst]) {
        if values.is_empty() {
            self.make_array(dst, 0);
            return;
        }
        debug_assert!(values.len() <= usize::from(u16::MAX));
        let start = self.program.constant_run(values);
        self.emit_raw(Op::MakeConstArray, dst, values.len() as u16, 0, start);
    }

    /// Defines dense element `index` of `arr` to `val`.
    pub fn define_array_element(&mut self, arr: Reg, val: Reg, index: u32) {
        self.emit_raw(Op::DefineArrayElement, val, arr, 0, index);
    }

    /// Allocates an empty plain object into `dst`.
    pub fn make_object(&mut self, dst: Reg) {
        self.emit_raw(Op::MakeObject, dst, 0, 0, 0);
    }

    /// Allocates a record object with distinct named properties from `values_base..`.
    pub fn make_object_literal(&mut self, dst: Reg, keys: &[&str], values_base: Reg) {
        if keys.is_empty() {
            self.make_object(dst);
            return;
        }
        if keys.len() == 1 || !all_distinct(keys) {
            self.emit_sequential_object(dst, keys, values_base);
            return;
        }
        let atoms: SmallVec<[Atom; crate::bytecode::INLINE_OBJECT_SITE_ATOMS]> =
            keys.iter().map(|k| self.program.atom(k)).collect();
        let site = self.program.object_sites.len() as u32;
        self.program.object_sites.push(ObjectSite { atoms });
        if keys.len() == MAKE_OBJECT2_LEN {
            self.emit_raw(Op::MakeObject2, dst, values_base, values_base + 1, site);
        } else {
            self.emit_raw(
                Op::MakeObjectLiteral,
                dst,
                values_base,
                keys.len() as u16,
                site,
            );
        }
    }

    fn emit_sequential_object(&mut self, dst: Reg, keys: &[&str], values_base: Reg) {
        self.make_object(dst);
        for (i, key) in keys.iter().enumerate() {
            self.set_field(dst, key, values_base + i as Reg);
        }
    }

    /// Reads named property `name` of `obj` into `dst`.
    pub fn get_field(&mut self, dst: Reg, obj: Reg, name: &str) {
        let atom = self.program.atom(name);
        let cache = self.program.alloc_cache_site();
        self.emit_raw(Op::GetField, dst, FieldBase::register(obj).0, cache, atom);
    }

    /// Writes `val` to named property `name` of `obj`.
    pub fn set_field(&mut self, obj: Reg, name: &str, val: Reg) {
        let atom = self.program.atom(name);
        let cache = self.program.alloc_cache_site();
        self.emit_raw(Op::SetFieldStrict, val, obj, cache, atom);
    }

    /// Reads computed element `obj[key]` into `dst`.
    pub fn get_index(&mut self, dst: Reg, obj: Reg, key: Reg) {
        self.emit_raw(Op::GetIndex, dst, obj, key, 0);
    }

    /// Writes `val` to computed element `obj[key]`.
    pub fn set_index(&mut self, obj: Reg, key: Reg, val: Reg) {
        self.emit_raw(Op::SetIndex, val, obj, key, 1);
    }

    /// Instantiates a closure for function `id` into `dst`.
    pub fn make_closure(&mut self, dst: Reg, id: FuncId) {
        self.emit_raw(Op::MakeClosure, dst, 0, 0, id.0);
    }

    /// Calls `callee` with `receiver` and `argc` arguments at `args_base..`.
    pub fn call(&mut self, dst: Reg, callee: Reg, receiver: Reg, args_base: Reg, argc: u16) {
        let imm = ImmediateLayout::call_immediate(args_base, argc, false, false);
        self.emit_raw(Op::Call, dst, callee, receiver, imm);
    }

    /// Finalizes this function body and writes it into the parent [`ProgramBuilder`].
    pub fn finish(mut self) -> Result<(), String> {
        self.apply_patches()?;
        let handlers = self.resolve_handlers()?;
        let id = self.id.0 as usize;
        let params = self.params;
        let locals = self.local_atoms.len() as u16;
        let parameter_atoms = self.local_atoms[..usize::from(params)].to_vec().into();
        let function = BcFunction {
            parent: self.parent,
            name: self.name,
            params,
            length: params,
            parameter_atoms,
            rest: self.rest,
            simple_parameters: !self.rest,
            strict: true,
            constructible: false,
            prototype_unobservable: false,
            locals,
            local_atoms: self.local_atoms.into(),
            declared_functions: self.declared_functions.into(),
            code: self.code,
            wide: self.wide,
            registers: self.high_water_reg,
            undefined_register: self.undefined_register,
            handlers,
            ..BcFunction::default()
        };
        self.program.functions[id] = Some(function);
        Ok(())
    }

    fn emit_raw(&mut self, op: Op, a: Reg, b: Reg, c: Reg, imm: u32) -> usize {
        let c = self.resolved_cache(op, b, c, imm);
        let instr = Instr::try_new(op, a, b, c, imm)
            .unwrap_or_else(|| self.push_wide(WideInstruction::new(op, a, b, c, imm)));
        let pc = self.code.len();
        self.code.push(instr);
        pc
    }

    fn resolved_cache(&mut self, op: Op, b: Reg, c: Reg, imm: u32) -> Reg {
        if c != SHARED_UNCACHED_SITE {
            return c;
        }
        if op.traits().has(crate::bytecode::Traits::FIELD_LEAF) && b != FieldBase::NESTED {
            self.program.name_shared_site(false, imm)
        } else if op.traits().has(crate::bytecode::Traits::STRICT_STORE) {
            self.program.name_shared_site(true, imm)
        } else {
            c
        }
    }

    fn push_wide(&mut self, wide: WideInstruction) -> Instr {
        let index = self.wide.len();
        self.wide.push(wide);
        Instr::wide(index).unwrap_or_else(|| {
            self.wide.pop();
            self.packed_error = true;
            Instr::new(Op::Nop, 0, 0, 0, 0)
        })
    }

    fn apply_patches(&mut self) -> Result<(), String> {
        if self.packed_error {
            return Err("wide instruction index overflow".into());
        }
        let patches = std::mem::take(&mut self.jump_patches);
        for patch in patches {
            let target = self
                .labels
                .get(patch.label.0 as usize)
                .and_then(|pos| *pos)
                .ok_or_else(|| "unbound jump label".to_owned())?;
            self.patch_jump(patch.pc, target)?;
        }
        Ok(())
    }

    fn patch_jump(&mut self, pc: usize, target: u32) -> Result<(), String> {
        let instr = self.code[pc];
        if instr.is_wide() {
            let wide = self
                .wide
                .get_mut(instr.wide_index())
                .ok_or_else(|| "missing wide jump target".to_owned())?;
            wide.set_jump_target(target);
            return Ok(());
        }
        let mut patched = instr;
        if patched.try_set_jump_target(target) {
            self.code[pc] = patched;
            return Ok(());
        }
        let mut wide = patched.as_wide();
        wide.set_jump_target(target);
        let wide_instr = self.push_wide(wide);
        if self.packed_error {
            return Err("wide instruction index overflow".into());
        }
        self.code[pc] = wide_instr;
        Ok(())
    }

    fn resolve_handlers(&self) -> Result<crate::heap::ThinBoxSlice<Handler>, String> {
        let mut resolved = Vec::with_capacity(self.handler_patches.len());
        for patch in &self.handler_patches {
            let pos = |l: Label| {
                self.labels
                    .get(l.0 as usize)
                    .and_then(|v| *v)
                    .ok_or_else(|| "unbound handler label".to_owned())
            };
            resolved.push(Handler {
                start: pos(patch.start)?,
                end: pos(patch.end)?,
                target: pos(patch.target)?,
                slot: patch.catch_local.map(|l| ThrownValueSlot::Local(l.0)),
                return_target: None,
                return_slot: None,
                with_depth: 0,
            });
        }
        Ok(resolved.into())
    }
}

fn all_distinct(keys: &[&str]) -> bool {
    for (i, left) in keys.iter().enumerate() {
        if keys[i + 1..].contains(left) {
            return false;
        }
    }
    true
}
