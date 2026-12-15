//! Function compiler core: scope stack.

use super::*;

impl LexicalNames {
    /// The position the next binding takes.
    pub(super) fn end(&self) -> u32 {
        self.bindings.len() as u32
    }

    /// Closes the bindings from `start` on, innermost first, so each name's innermost binding
    /// is again the one the closed binding shadowed.
    fn unwind(&mut self, start: u32) {
        for binding in self.bindings.drain(start as usize..).rev() {
            match binding.shadowed {
                Some(shadowed) => self.innermost.insert(binding.source.raw(), shadowed),
                None => self.innermost.remove(&binding.source.raw()),
            };
        }
    }

    fn declare(&mut self, source: Atom, target: Atom, kind: LexicalBindingKind, scope: u32) {
        let shadowed = self.innermost.insert(source.raw(), self.end());
        self.bindings.push(LexicalBinding {
            source,
            target,
            kind,
            constant: None,
            scope,
            shadowed,
        });
    }

    /// The positions of `source`'s bindings in `live`, innermost first: those past it belong to
    /// function compilers already finished, those before it to enclosing ones.
    fn positions(
        &self,
        source: Atom,
        live: std::ops::Range<u32>,
    ) -> impl Iterator<Item = u32> + '_ {
        let std::ops::Range { start, end } = live;
        std::iter::successors(self.innermost.get(&source.raw()).copied(), move |at| {
            self.bindings[*at as usize].shadowed
        })
        .skip_while(move |at| *at >= end)
        .take_while(move |at| *at >= start)
    }
}

impl<'a, 'b> FunctionCompiler<'a, 'b> {
    /// Where this function's open lexical bindings end.
    fn lexical_top(&self) -> u32 {
        self.lexical
            .scopes
            .last()
            .map_or(self.lexical.base, |scope| scope.bindings.end)
    }

    /// The positions of this function's bindings of `atom`, innermost first.
    fn lexical_positions(&self, atom: Atom) -> impl Iterator<Item = u32> + '_ {
        self.owner
            .names
            .lexical
            .positions(atom, self.lexical.base..self.lexical_top())
    }

    pub(super) fn lexical_binding(&self, at: u32) -> &LexicalBinding {
        &self.owner.names.lexical.bindings[at as usize]
    }

    /// This function's bindings of `atom`, innermost first.
    pub(super) fn lexical_bindings_of(&self, atom: Atom) -> impl Iterator<Item = &LexicalBinding> {
        self.lexical_positions(atom)
            .map(move |at| self.lexical_binding(at))
    }

    /// The bindings lexical scope `index` declares.
    pub(super) fn scope_bindings(&self, index: usize) -> &[LexicalBinding] {
        let range = &self.lexical.scopes[index].bindings;
        &self.owner.names.lexical.bindings[range.start as usize..range.end as usize]
    }

    /// The position of the binding of `atom` a read here resolves to: inside a `with`, only the
    /// scopes opened within it bind.
    pub(super) fn visible_lexical_position(&self, atom: Atom) -> Option<u32> {
        self.lexical_positions(atom).find(|at| {
            let scope = self.lexical_binding(*at).scope as usize;
            self.with_depth == 0 || self.lexical.scopes[scope].with_depth >= self.with_depth
        })
    }

    pub(super) fn active_lexical_binding(&self, atom: Atom) -> Option<Atom> {
        self.visible_lexical_position(atom)
            .map(|at| self.lexical_binding(at).target)
    }

    pub(super) fn resolve_lexical(&self, atom: Atom) -> Atom {
        self.active_lexical_binding(atom).unwrap_or(atom)
    }

    /// Whether `atom` is a var of this function's frame. A script's root keeps none: its vars
    /// are the global object's, which a root whose names resolve statically reaches by name, as
    /// its functions do (`name_row`).
    pub(in crate::compile) fn frame_var(&self, atom: Atom) -> bool {
        self.function_scope.contains(atom.index())
            && (self.function_id != 0
                || self.owner.script.module_goal
                || self.owner.eval_context.is_some()
                || self.owner.names.dynamic_binding_scopes != 0)
    }

    pub(super) fn is_compiler_binding(&self, atom: Atom) -> bool {
        self.owner.atoms[atom.index()].starts_with('\0')
    } // AUDIT(TOD-2540 #69) open work order (do it, then delete this comment; never delete it unfixed): Answer from the atom-kind column set at intern instead of probing a NUL prefix with starts_with.

    /// Opens a lexical scope, empty until `declare_lexical` binds its names.
    fn open_lexical_scope(&mut self, folds_constants: bool) {
        let top = self.lexical_top();
        self.owner.names.lexical.unwind(top);
        self.lexical.pushes += 1;
        self.lexical.scopes.push(LexicalScope {
            bindings: top..top,
            folds_constants,
            catch_parameter: false,
            with_depth: self.with_depth,
            capture_layer: None,
            slots: None,
        });
    }

    /// The position of the innermost scope's binding of `source`, where it binds one.
    fn innermost_scope_binding(&self, source: Atom) -> Option<u32> {
        let start = self.lexical.scopes.last()?.bindings.start;
        self.lexical_positions(source)
            .next()
            .filter(|at| *at >= start)
    }

    /// Binds `source` to `target` in the innermost scope as a `kind` binding; a source the scope
    /// binds already takes `target` and keeps its kind.
    fn declare_lexical(&mut self, source: Atom, target: Atom, kind: LexicalBindingKind) {
        match self.innermost_scope_binding(source) {
            Some(at) => self.owner.names.lexical.bindings[at as usize].target = target,
            None => self.add_lexical_binding(source, target, kind),
        }
    }

    /// Adds a binding of `source`, which the innermost scope does not bind yet.
    fn add_lexical_binding(&mut self, source: Atom, target: Atom, kind: LexicalBindingKind) {
        let top = self.lexical_top();
        let names = &mut self.owner.names.lexical;
        names.unwind(top);
        let scope = self.lexical.scopes.len() - 1;
        names.declare(source, target, kind, scope as u32);
        self.lexical.scopes[scope].bindings.end += 1;
    }

    /// Makes the innermost scope's binding of `source` immutable.
    fn mark_lexical_immutable(&mut self, source: Atom) {
        if let Some(at) = self.innermost_scope_binding(source) {
            self.owner.names.lexical.bindings[at as usize].kind = LexicalBindingKind::Immutable;
        }
    }

    /// Opens a scope binding `source` alone, to `target`.
    pub(in crate::compile) fn push_lexical_binding(
        &mut self,
        source: Atom,
        target: Atom,
        kind: LexicalBindingKind,
    ) {
        self.open_lexical_scope(true);
        self.declare_lexical(source, target, kind);
    }

    pub(in crate::compile) fn push_private_bindings(&mut self, bindings: Vec<(Atom, Atom)>) {
        self.open_lexical_scope(true);
        for (source, target) in bindings {
            self.declare_lexical(source, target, LexicalBindingKind::PrivateName);
        }
    }

    /// Opens the scope of a body's lexical declarations, each bound to itself; one any
    /// declaration makes immutable is immutable, every other mutable.
    pub(in crate::compile) fn push_body_lexical_bindings(
        &mut self,
        bindings: &[(Atom, LexicalBindingKind)],
    ) {
        self.open_lexical_scope(true);
        for &(atom, kind) in bindings {
            self.declare_lexical(atom, atom, LexicalBindingKind::Mutable);
            if kind == LexicalBindingKind::Immutable {
                self.mark_lexical_immutable(atom);
            }
        }
    }

    /// Binds the names `declaration` declares in the innermost scope.
    fn map_declaration_lexicals(&mut self, declaration: &VariableDeclaration<'_>) {
        for item in &declaration.declarations {
            self.map_pattern_lexicals(&item.id);
            if super::super::is_immutable_binding_declaration(declaration.kind) {
                let mut names = Vec::new();
                super::super::early::collect_pattern_names(&item.id, &mut names);
                for name in &names {
                    let atom = self.owner.atom(name);
                    self.mark_lexical_immutable(atom);
                }
            }
        }
    }

    /// Opens the scope of a loop head's lexical `declaration` and its dead zones.
    pub(in crate::compile) fn push_declaration_lexical_scope(
        &mut self,
        declaration: &VariableDeclaration<'_>,
    ) {
        self.open_lexical_scope(true);
        self.map_declaration_lexicals(declaration);
        self.initialize_lexical_scope();
    }

    pub(in crate::compile) fn push_function_name_binding(&mut self, name: Atom, binding: Atom) {
        self.open_lexical_scope(false);
        self.declare_lexical(name, binding, LexicalBindingKind::FunctionName);
    }

    pub(in crate::compile) fn lexical_binding_kind(&self, atom: Atom) -> LexicalBindingKind {
        self.lexical_bindings_of(atom)
            .next()
            .map_or(LexicalBindingKind::Mutable, |binding| binding.kind)
    }

    pub(super) fn lexical_scope_slots(&mut self) -> Vec<u16> {
        match self.lexical.scopes.len().checked_sub(1) {
            Some(innermost) => self.lexical_scope_slots_of(innermost).to_vec(),
            None => Vec::new(),
        }
    }

    /// The plan of the clone emitted; none when the scope has no environment slots.
    pub(in crate::compile) fn clone_lexical_environment(&mut self) -> Option<usize> {
        let slots = self.lexical_scope_slots();
        self.clone_environment_slots(slots)
    }

    /// The next-iteration clone of the innermost (loop head) scope, with the slots its body
    /// block joined to the head plan (`iteration_body`).
    pub(in crate::compile) fn clone_lexical_iteration_environment(&mut self, body: &[u16]) {
        let slots = self.lexical_scope_slots();
        self.clone_iteration_environment(slots, body);
    }

    pub(in crate::compile) fn initialize_lexical_scope(&mut self) {
        let slots = self.lexical_scope_slots();
        self.clone_block_environment_slots(slots.clone());
        self.initialize_tdz_slots(slots);
    }

    pub(in crate::compile) fn initialize_tdz_slots(&mut self, mut slots: Vec<u16>) {
        slots.sort_unstable();
        slots.dedup();
        for slot in slots {
            self.emit(
                Op::InitializeTdz,
                Register::from_raw(0),
                Register::from_raw(0),
                Register::from_raw(0),
                u32::from(slot),
            );
        }
    }

    pub(in crate::compile) fn pop_lexical_scope(&mut self) {
        if let Some(scope) = self.lexical.scopes.pop() {
            self.owner.names.lexical.unwind(scope.bindings.start);
        }
    }

    pub(in crate::compile) fn push_lexical_scope(&mut self, body: &[Statement<'_>]) {
        self.open_lexical_scope(true);
        for statement in body {
            self.collect_lexical_binding(statement);
        }
        self.initialize_lexical_scope();
    }

    pub(in crate::compile) fn push_switch_lexical_scope(&mut self, cases: &[SwitchCase<'_>]) {
        self.open_lexical_scope(false);
        for statement in cases.iter().flat_map(|case| &case.consequent) {
            self.collect_lexical_binding(statement);
        }
        self.initialize_lexical_scope();
    }

    fn collect_lexical_binding(&mut self, statement: &Statement<'_>) {
        match super::super::early::statement_without_labels(statement) {
            Statement::VariableDeclaration(declaration)
                if super::super::is_lexical_binding_declaration(declaration.kind) =>
            {
                self.map_declaration_lexicals(declaration);
            }
            Statement::ClassDeclaration(class) => {
                if let Some(identifier) = &class.id {
                    let source = self.owner.atom(identifier.name.as_str());
                    let target =
                        self.hidden_local(&format!("\0quench:block-class:{}", identifier.name));
                    self.declare_lexical(source, target, LexicalBindingKind::Mutable);
                }
            }
            Statement::FunctionDeclaration(function) => {
                if let Some(identifier) = &function.id {
                    let source = self.owner.atom(identifier.name.as_str());
                    let target =
                        self.hidden_local(&format!("\0quench:block-function:{}", identifier.name));
                    self.declare_lexical(source, target, LexicalBindingKind::Mutable);
                }
            }
            _ => {}
        }
    }

    pub(in crate::compile) fn scoped_statements(&mut self, body: &[Statement<'_>]) {
        // An empty block declares nothing and runs nothing.
        if body.is_empty() {
            return;
        }
        let has_using = Self::has_using_declarations(body);
        let disposal_error = has_using.then(|| self.frame_temporary("using-error"));
        if has_using {
            self.push_disposal_scope();
            self.push_disposal_context();
        }
        self.push_lexical_scope(body);
        self.emit_hoisted(body);
        let disposal_body_start = self.code.len() as u32;
        self.statements(body);
        let disposal_body_end = self.code.len() as u32;
        self.pop_lexical_scope();
        if let Some(error) = disposal_error {
            let context = self
                .pending
                .finally_contexts
                .pop()
                .expect("block disposal context");
            self.emit_disposal_scope_exit(
                disposal_body_start,
                disposal_body_end,
                error,
                Some(context),
            );
            self.pop_disposal_scope();
        }
    }

    pub(in crate::compile) fn push_catch_binding(
        &mut self,
        handler: &CatchClause<'_>,
        binding: Option<Atom>,
    ) {
        self.open_lexical_scope(true);
        let mut requires_initialization = false;
        if let Some(parameter) = &handler.param {
            match (&parameter.pattern, binding) {
                (BindingPattern::BindingIdentifier(identifier), Some(binding)) => {
                    let source = self.owner.atom(identifier.name.as_str());
                    self.declare_lexical(source, binding, LexicalBindingKind::Mutable);
                }
                (pattern, _) => {
                    self.map_pattern_lexicals(pattern);
                    requires_initialization = true;
                }
            }
        }
        // Annex B permits redeclaration only for a simple catch identifier. Marking the scope
        // changes its capture projection, so it counts as a fresh lexical state.
        self.lexical
            .scopes
            .last_mut()
            .expect("catch binding scope was just pushed")
            .catch_parameter = !requires_initialization;
        self.lexical.pushes += 1;
        if requires_initialization {
            self.initialize_lexical_scope();
        }
    }

    /// Binds each name `pattern` binds in the innermost scope to a block binding of its own,
    /// keeping a name's first binding.
    fn map_pattern_lexicals(&mut self, pattern: &BindingPattern<'_>) {
        match pattern {
            BindingPattern::BindingIdentifier(identifier) => {
                let atom = self.owner.atom(identifier.name.as_str());
                if self.innermost_scope_binding(atom).is_none() {
                    let target = self.hidden_local(&format!(
                        "{}{}",
                        crate::bytecode::BLOCK_BINDING_MARKER,
                        identifier.name
                    ));
                    self.add_lexical_binding(atom, target, LexicalBindingKind::Mutable);
                }
            }
            BindingPattern::ObjectPattern(pattern) => {
                for property in &pattern.properties {
                    self.map_pattern_lexicals(&property.value);
                }
                if let Some(rest) = &pattern.rest {
                    self.map_pattern_lexicals(&rest.argument);
                }
            }
            BindingPattern::ArrayPattern(pattern) => {
                for element in pattern.elements.iter().flatten() {
                    self.map_pattern_lexicals(element);
                }
                if let Some(rest) = &pattern.rest {
                    self.map_pattern_lexicals(&rest.argument);
                }
            }
            BindingPattern::AssignmentPattern(pattern) => self.map_pattern_lexicals(&pattern.left),
        }
    }
}
