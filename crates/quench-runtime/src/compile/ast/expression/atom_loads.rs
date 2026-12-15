//! Expression compilation: atom loads.

use super::*;

impl FunctionCompiler<'_, '_> {
    pub(crate) fn load_name(&mut self, name: &str) -> Register {
        let atom = self.owner.atom(name);
        self.load_atom(atom)
    }

    pub(in crate::compile::ast) fn parameter_binding_atom(&self, atom: Atom) -> Atom {
        if self.parameters.context
            && &self.owner.atoms[atom.index()] == "arguments"
            && let Some(slot) = self.parameters.arguments_slot
        {
            self.locals[usize::from(slot)]
        } else {
            atom
        }
    }

    pub(crate) fn load_atom(&mut self, atom: Atom) -> Register {
        self.load_atom_reference(atom, None)
    }

    /// The declaration index of script-top-level lexical `atom` for a read or write of it that no
    /// `with` or, from a nested function, sloppy direct eval can shadow. Such a name is the script's
    /// own global binding, which `LoadGlobalLexical` and `StoreGlobalLexical` reach by index. The
    /// root's own reads and its declarations' initializations take it too: a direct eval cannot
    /// shadow the root's own top-level lexicals (a conflicting `var` is an early error).
    pub(super) fn root_lexical_declaration(&self, atom: Atom) -> Option<u32> {
        if self.with_depth != self.modes.inherited_with_depth
            || (self.function_id != 0 && !self.outer_names_static())
        {
            return None;
        }
        self.owner
            .root_lexical_atoms
            .iter()
            .position(|root| *root == atom)
            .and_then(|index| u32::try_from(index).ok())
    }

    /// Whether a read of `atom` that no static binding answers is the global `undefined`: the
    /// global object's non-writable, non-configurable property, which a global lexical cannot
    /// shadow (an early error), where no `with`, direct eval or eval code around the read can
    /// bind the name.
    fn global_undefined(&self, atom: Atom) -> bool {
        self.with_depth == 0
            && self.owner.names.dynamic_binding_scopes == 0
            && self.owner.eval_context.is_none()
            && &self.owner.atoms[atom.index()] == "undefined"
    }

    /// By-name fallback for a read the compiler cannot place in a slot. A nested function's read of
    /// a script-top-level lexical takes `LoadGlobalLexical` by its declaration index instead.
    pub(in crate::compile::ast) fn load_atom_reference(
        &mut self,
        atom: Atom,
        receiver: Option<Register>,
    ) -> Register {
        if let Some(register) = self.static_atom_reference(atom) {
            return register;
        }
        let atom = self.resolve_dynamic_reference_atom(atom);
        if receiver.is_none() && self.global_undefined(atom) {
            return self.literal(Constant::Undefined);
        }
        if receiver.is_none()
            && let Some(declaration) = self.root_lexical_declaration(atom)
        {
            let dst = self.reg();
            let cache = self.owner.cache_site();
            self.emit(
                Op::LoadGlobalLexical,
                dst,
                Register::from_raw(0),
                Register::from_raw(cache),
                declaration,
            );
            return dst;
        }
        let dst = self.reg();
        let cache = self.owner.cache_site();
        match receiver {
            Some(receiver) => {
                self.emit(Op::LoadNameCall, dst, receiver, Register::from_raw(cache), atom.raw());
            }
            None => {
                self.emit(Op::LoadName, dst, Register::from_raw(0), Register::from_raw(cache), atom.raw());
            }
        }
        dst
    }

    /// The atom a by-name reference resolves through when no static binding applies.
    pub(super) fn resolve_dynamic_reference_atom(&self, atom: Atom) -> Atom {
        let atom = self.parameter_binding_atom(atom);
        self.lexical_reference(atom).unwrap_or(atom)
    }

    /// The active lexical binding a reference to `atom` resolves to, if any: a sloppy direct eval
    /// may shadow a function-name binding, so that one is not taken.
    fn lexical_reference(&self, atom: Atom) -> Option<Atom> {
        if self.modes.dynamic_eval
            && self.lexical_binding_kind(atom) == LexicalBindingKind::FunctionName
        {
            None
        } else {
            self.active_lexical_binding(atom)
        }
    }

    /// Whether names bound by enclosing functions resolve statically here: no direct eval in
    /// this function can add a var that shadows them. A strict function's eval code is strict
    /// and so keeps its vars to itself (ECMA-262 19.2.1.1), which leaves a strict direct eval
    /// harmless; only a sloppy one forces by-name resolution.
    pub(in crate::compile::ast) fn outer_names_static(&self) -> bool {
        !self.modes.dynamic_eval || self.strict
    }

    /// Loads a reference that resolves statically to a promoted register, a frame local or a
    /// closure capture; `None` leaves it to by-name resolution.
    pub(in crate::compile::ast) fn static_atom_reference(
        &mut self,
        atom: Atom,
    ) -> Option<Register> {
        let last_operand = std::mem::take(&mut self.last_operand);
        let atom = self.parameter_binding_atom(atom);
        let compiler_binding = self.is_compiler_binding(atom);
        let lexical = self.lexical_reference(atom);
        let atom = lexical.unwrap_or(atom);
        if self.reads_frame_local(atom, lexical.is_some(), compiler_binding)
            && let Some(slot) = self.regs.local_slots.get(&atom).copied()
        {
            return Some(self.frame_local_read(atom, slot, last_operand));
        }
        if (compiler_binding || (self.with_depth == 0 && self.outer_names_static()))
            && let Some((depth, slot)) = self.scopes.find(atom)
        {
            return Some(self.capture_read(atom, depth, slot));
        }
        None
    }

    /// Whether a read of `atom` may take a frame local: a read under a `with` only does for a
    /// name the `with` cannot shadow, and a plain var only when its frame holds it.
    fn reads_frame_local(&self, atom: Atom, lexical: bool, compiler_binding: bool) -> bool {
        (self.with_depth == self.modes.inherited_with_depth || lexical || compiler_binding)
            && (self.frame_var(atom) || lexical || compiler_binding)
    }

    /// Reads the frame local `atom` in its promoted register, or its slot `slot`, or the callee.
    fn frame_local_read(&mut self, atom: Atom, slot: u16, last_operand: bool) -> Register {
        if let Some(register) = self.local_register(atom) {
            return self.copy_unless_clobbered(atom, register, last_operand);
        }
        let dst = self.reg();
        if self.reads_own_callee(atom) {
            self.emit(
                Op::LoadCallee,
                dst,
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            );
        } else {
            self.emit(
                Op::LoadLocal,
                dst,
                Register::from_raw(0),
                Register::from_raw(0),
                u32::from(slot),
            );
        }
        dst
    }

    /// The register a read of the local `atom` in `register` takes its value from: `register`
    /// itself when the read is the last operand or `atom` is not clobbered, else a copy of it.
    fn copy_unless_clobbered(
        &mut self,
        atom: Atom,
        register: Register,
        last_operand: bool,
    ) -> Register {
        if last_operand || !self.local_is_clobbered(atom) {
            return register;
        }
        let copy = self.reg();
        self.emit(Op::Move, copy, register, Register::from_raw(0), 0);
        copy
    }

    /// Whether a read of `atom` is a read of the function's own name binding
    /// (`SELF_BINDING_MARKER`), which holds the running function itself, the callee its
    /// activation records: such a read is `LoadCallee`, so a body whose closures do not
    /// capture the name needs no local slot for it (`frame_registers::drop_unread_self_binding`).
    /// A generator or async body resumes after its call returned, so it keeps reading its slot.
    pub(super) fn reads_own_callee(&self, atom: Atom) -> bool {
        !self.kind.is_generator()
            && !self.kind.is_async()
            && self.owner.atoms[atom.index()].contains(crate::bytecode::SELF_BINDING_MARKER)
    }

    pub(in crate::compile::ast) fn annex_b_outer_binding_allowed(
        &self,
        atom: Atom,
        declaration_start: u32,
    ) -> bool {
        let parameter_binding = self
            .regs
            .local_slots
            .get(&atom)
            .is_some_and(|slot| usize::from(*slot) < self.parameters.local_count);
        !parameter_binding && !self.annex_b_collisions.contains(declaration_start)
    }

    pub(in crate::compile::ast) fn has_immutable_capture(&mut self, atom: Atom) -> bool {
        self.captured_binding_kind(atom) == Some(LexicalBindingKind::Immutable)
    }

    pub(super) fn has_function_name_capture(&mut self, atom: Atom) -> bool {
        self.captured_binding_kind(atom) == Some(LexicalBindingKind::FunctionName)
    }

    /// The kind of the nearest captured binding of `atom`: an inner binding shadows outer
    /// ones, so only the first scope that binds the name decides.
    pub(super) fn captured_binding_kind(&self, atom: Atom) -> Option<LexicalBindingKind> {
        let name = &self.owner.atoms[atom.index()];
        let markers = LexicalBindingKind::ALL.map(|kind| {
            let marker = self
                .owner
                .atoms
                .find(&format!("{}{name}", kind.capture_prefix()));
            (kind, marker)
        });
        // The nearest scope binding the name or one of its markers decides; there a marker
        // gives its kind before the plain binding does.
        let nearest = |atom: Atom| self.scopes.find(atom).map(|(depth, _)| depth);
        let candidates = markers
            .iter()
            .filter_map(|(kind, marker)| Some((nearest((*marker)?)?, *kind)))
            .chain(nearest(atom).map(|depth| (depth, LexicalBindingKind::Mutable)));
        let mut decided: Option<(usize, LexicalBindingKind)> = None;
        for (depth, kind) in candidates {
            if decided.is_none_or(|(nearest, _)| depth < nearest) {
                decided = Some((depth, kind));
            }
        }
        decided.map(|(_, kind)| kind)
    }

    pub(super) fn throw_immutable_binding(&mut self, atom: Atom) {
        let _ = self.load_atom(atom);
        let constructor = self.load_name(crate::bytecode::INTRINSIC_TYPE_ERROR_BINDING);
        let message = self.literal(Constant::String(ASSIGNMENT_TO_CONSTANT.into()));
        let argument = self.reg();
        self.emit(Op::Move, argument, message, Register::from_raw(0), 0);
        let error = self.reg();
        self.emit(Op::Construct, error, constructor, argument, 1);
        self.emit(
            Op::Throw,
            error,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
    }
}
