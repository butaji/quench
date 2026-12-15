//! Expression compilation: atom stores.

use super::*;

/// The binding a store of an atom writes, as `store_atom_with_initialization` reads it.
struct StoredBinding {
    /// The binding the store names, before a lexical binding shadows it (`parameter_binding_atom`).
    source: Atom,
    kind: LexicalBindingKind,
    /// The active lexical binding of `source`, if one shadows it.
    lexical: Option<Atom>,
    /// The name the store writes: `lexical` if any, else `source`.
    atom: Atom,
    /// A local of this function holds `atom`.
    local: bool,
    compiler_binding: bool,
    /// A reassignment of an immutable binding, which the store refuses.
    immutable_lexical: bool,
}

impl FunctionCompiler<'_, '_> {
    /// Whether `store_atom_with_initialization` of `atom` writes only this activation's
    /// own local (a register or a local slot): no `with` object, dynamic scope, global mirror
    /// or immutable binding can observe or refuse it, so it runs no guest code and never throws.
    pub(in crate::compile::ast) fn stores_locally(&self, atom: Atom, initializing: bool) -> bool {
        let source_atom = self.parameter_binding_atom(atom);
        let binding_kind = self.lexical_binding_kind(source_atom);
        if self.modes.dynamic_eval
            || self.with_depth != 0
            || self.with_depth != self.modes.inherited_with_depth
            || (!initializing && binding_kind != LexicalBindingKind::Mutable)
            || self.is_class_binding(source_atom)
        {
            return false;
        }
        let lexical = self.active_lexical_binding(source_atom);
        let compiler_binding = self.is_compiler_binding(source_atom);
        let atom = lexical.unwrap_or(source_atom);
        if self.is_class_binding(atom) {
            return false;
        }
        self.has_promoted_slot(atom, lexical.is_some(), compiler_binding)
    }

    /// Whether the binding `atom` is a class's own binding (its name is compiler-generated).
    fn is_class_binding(&self, atom: Atom) -> bool {
        self.owner.atoms[atom.index()].contains("\0quench:class-binding:")
    }

    /// Whether the local `atom` has a register slot a store may write: a binding of this frame or
    /// a lexical or compiler binding, and not a mirrored module or script binding of the top level.
    fn has_promoted_slot(&self, atom: Atom, lexical: bool, compiler_binding: bool) -> bool {
        let mirrored = !lexical
            && !compiler_binding
            && self.function_id == 0
            && !self.owner.script.module_goal;
        !mirrored
            && (self.frame_var(atom) || lexical || compiler_binding)
            && self.regs.local_slots.contains_key(&atom)
    }

    pub(crate) fn store_atom(&mut self, atom: Atom, value: Register) {
        self.store_atom_with_initialization(atom, value, false);
    }

    pub(crate) fn initialize_atom(&mut self, atom: Atom, value: Register) {
        self.store_atom_with_initialization(atom, value, true);
    }

    /// The promoted register that `store_atom` writes an assignment to `atom` into with a plain
    /// `Move`, after the value is computed: no check or environment lookup comes before it that
    /// could throw. The value may then be computed straight into the register (`expression_into`).
    /// `None` for any other binding, which keeps the value in its own register.
    pub(in crate::compile::ast) fn plain_store_register(&self, atom: Atom) -> Option<Register> {
        let source_atom = self.parameter_binding_atom(atom);
        if self.modes.dynamic_eval
            || self.with_depth != self.modes.inherited_with_depth
            || self.active_lexical_binding(source_atom).is_some()
            || self.is_compiler_binding(source_atom)
            || self.lexical_binding_kind(source_atom) != LexicalBindingKind::Mutable
            || !self.frame_var(source_atom)
            || !self.regs.local_slots.contains_key(&source_atom)
        {
            return None;
        }
        self.local_register(source_atom)
    }

    pub(in crate::compile::ast) fn store_atom_with_initialization(
        &mut self,
        atom: Atom,
        value: Register,
        initializing: bool,
    ) {
        let binding = self.stored_binding(atom, initializing);
        if self.is_function_name_store(&binding, initializing) {
            if self.strict {
                self.throw_immutable_binding(binding.source);
            }
            return;
        }
        if self.is_immutable_store(&binding) {
            self.throw_immutable_binding(binding.atom);
            return;
        }
        self.emit_binding_store(&binding, value, initializing);
    }

    /// The binding a store of `atom` writes, with the facts its checks and writes read, each proved once.
    fn stored_binding(&self, atom: Atom, initializing: bool) -> StoredBinding {
        let source = self.parameter_binding_atom(atom);
        let kind = self.lexical_binding_kind(source);
        let immutable_lexical = !initializing
            && kind == LexicalBindingKind::Immutable
            && (self.with_depth == self.modes.inherited_with_depth
                || self.active_lexical_binding(source).is_some());
        let compiler_binding = self.is_compiler_binding(source);
        let lexical = if self.modes.dynamic_eval && kind == LexicalBindingKind::FunctionName {
            None
        } else {
            self.active_lexical_binding(source)
        };
        let atom = lexical.unwrap_or(source);
        // A captured binding is only reached when no local binding shadows it.
        let local = self.regs.local_slots.contains_key(&atom);
        StoredBinding {
            source,
            kind,
            lexical,
            atom,
            local,
            compiler_binding,
            immutable_lexical,
        }
    }

    /// Whether a store of `binding` assigns a function's own name, which a strict store throws on and a sloppy one ignores.
    fn is_function_name_store(&mut self, binding: &StoredBinding, initializing: bool) -> bool {
        !initializing
            && ((!self.modes.dynamic_eval
                && binding.kind == LexicalBindingKind::FunctionName
                && (self.with_depth == self.modes.inherited_with_depth
                    || binding.lexical.is_some()))
                || (self.with_depth == 0
                    && !self.modes.dynamic_eval
                    && !binding.local
                    && self.has_function_name_capture(binding.source)))
    }

    /// Whether a store of `binding` assigns a binding that refuses it: a class's own name, or an immutable one.
    fn is_immutable_store(&mut self, binding: &StoredBinding) -> bool {
        self.owner.atoms[binding.atom.index()].contains("\0quench:class-binding:")
            || binding.immutable_lexical
            || (self.with_depth == 0
                && !self.modes.dynamic_eval
                && !binding.local
                && self.has_immutable_capture(binding.atom))
    }

    fn emit_binding_store(&mut self, binding: &StoredBinding, value: Register, initializing: bool) {
        if let Some(slot) = self.frame_slot_store(binding) {
            self.store_frame_slot(binding.atom, value, slot, initializing);
            self.store_root_var_property(
                value,
                initializing,
                binding.lexical,
                binding.compiler_binding,
                binding.source,
            );
        } else if self.capture_store_allowed(binding, initializing)
            && let Some((depth, slot)) = self.scopes.find(binding.atom)
        {
            self.emit(
                Op::StoreCapture,
                value,
                Register::from_raw(0),
                Register::from_raw(0),
                crate::bytecode::ImmediateLayout::capture_immediate(depth, slot),
            );
        } else if let Some(declaration) = self.root_lexical_declaration(binding.atom) {
            let cache = self.owner.cache_site();
            self.emit(
                Op::StoreGlobalLexical,
                value,
                Register::from_raw(u16::from(initializing)),
                Register::from_raw(cache),
                declaration,
            );
        } else {
            let cache = self.owner.cache_site();
            self.emit(
                Op::StoreName,
                value,
                Register::from_raw(u16::from(initializing)),
                Register::from_raw(cache),
                binding.atom.raw(),
            );
        }
    }

    /// The local slot a store of `binding` writes: a binding of this frame, a lexical or a compiler binding.
    fn frame_slot_store(&self, binding: &StoredBinding) -> Option<u16> {
        let in_frame = (self.with_depth == self.modes.inherited_with_depth
            || binding.lexical.is_some()
            || binding.compiler_binding)
            && (self.frame_var(binding.atom)
                || binding.lexical.is_some()
                || binding.compiler_binding);
        if in_frame {
            self.regs.local_slots.get(&binding.atom).copied()
        } else {
            None
        }
    }

    fn capture_store_allowed(&self, binding: &StoredBinding, initializing: bool) -> bool {
        (self.with_depth == 0 || initializing)
            && (self.outer_names_static() || binding.compiler_binding)
    }

    fn store_frame_slot(&mut self, atom: Atom, value: Register, slot: u16, initializing: bool) {
        if let Some(register) = self.local_register(atom) {
            if register != value {
                self.emit(Op::Move, register, value, Register::from_raw(0), 0);
            }
        } else {
            self.emit(
                Op::StoreLocal,
                value,
                Register::from_raw(0),
                Register::from_raw(u16::from(initializing)),
                u32::from(slot),
            );
        }
    }

    /// A root `var` is the global object's property too, except in strict eval code,
    /// whose vars are the eval's own (`ResidualProgram::root_variables_are_local`).
    fn store_root_var_property(
        &mut self,
        value: Register,
        initializing: bool,
        lexical: Option<Atom>,
        compiler_binding: bool,
        source_atom: Atom,
    ) {
        if lexical.is_none()
            && !compiler_binding
            && self.function_id == 0
            && !self.owner.script.module_goal
            && !(self.strict && self.owner.eval_context.is_some())
        {
            let cache = self.owner.cache_site();
            self.emit(
                Op::StoreName,
                value,
                Register::from_raw(u16::from(initializing)),
                Register::from_raw(cache),
                source_atom.raw(),
            );
        }
    }

    pub(in crate::compile::ast) fn store_annex_b_outer(
        &mut self,
        atom: Atom,
        value: Register,
        declaration_start: u32,
    ) {
        if !self.annex_b_outer_binding_allowed(atom, declaration_start) {
            return;
        }
        if let Some(slot) = self.regs.local_slots.get(&atom).copied() {
            self.emit(
                Op::StoreVarBinding,
                value,
                Register::from_raw(0),
                Register::from_raw(0),
                u32::from(slot),
            );
        }
    }
}
