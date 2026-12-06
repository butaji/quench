//! Function compiler core: scope stack.

use super::*;

impl<'a, 'b> FunctionCompiler<'a, 'b> {
    pub(super) fn active_lexical_binding(&self, atom: Atom) -> Option<Atom> {
        self.lexical_scopes
            .iter()
            .rev()
            .filter(|scope| self.with_depth == 0 || scope.with_depth >= self.with_depth)
            .find_map(|scope| scope.bindings.get(&atom).copied())
    }

    pub(super) fn resolve_lexical(&self, atom: Atom) -> Atom {
        self.active_lexical_binding(atom).unwrap_or(atom)
    }

    /// Whether `atom` is a var of this function's frame. A script's root keeps none: its vars
    /// are the global object's, which a root whose names resolve statically reaches by name, as
    /// its functions do (`name_row`).
    pub(in crate::compile) fn frame_var(&self, atom: Atom) -> bool {
        self.function_scope.contains(&atom)
            && (self.function_id != 0
                || self.owner.module_goal
                || self.owner.eval_context.is_some()
                || self.owner.dynamic_binding_scopes != 0)
    }

    pub(super) fn is_compiler_binding(&self, atom: Atom) -> bool {
        self.owner.atoms[atom as usize].starts_with('\0')
    }

    pub(in crate::compile) fn push_lexical_bindings(&mut self, bindings: FxHashMap<Atom, Atom>) {
        self.push_lexical_bindings_with_immutability(bindings, FxHashSet::default());
    } // AUDIT(TOD-2540 #69) open work order (do it, then delete this comment; never delete it unfixed): Answer from the atom-kind column set at intern instead of probing a NUL prefix with starts_with.

    pub(in crate::compile) fn push_private_bindings(&mut self, bindings: FxHashMap<Atom, Atom>) {
        self.push_lexical_bindings(bindings);
        let scope = self
            .lexical_scopes
            .last_mut()
            .expect("private lexical scope");
        for kind in scope.kinds.values_mut() {
            *kind = LexicalBindingKind::PrivateName;
        }
    }

    pub(in crate::compile) fn push_body_lexical_bindings(
        &mut self,
        bindings: &[(Atom, LexicalBindingKind)],
    ) {
        self.push_immutable_lexical_bindings(
            bindings.iter().map(|(atom, _)| (*atom, *atom)).collect(),
            bindings
                .iter()
                .filter_map(|(atom, kind)| {
                    (*kind == LexicalBindingKind::Immutable).then_some(*atom)
                })
                .collect(),
        );
    }

    pub(in crate::compile) fn push_immutable_lexical_bindings(
        &mut self,
        bindings: FxHashMap<Atom, Atom>,
        immutable: FxHashSet<Atom>,
    ) {
        self.push_lexical_bindings_with_immutability(bindings, immutable);
    }

    pub(in crate::compile) fn map_declaration_lexicals(
        &mut self,
        declaration: &VariableDeclaration<'_>,
        bindings: &mut FxHashMap<Atom, Atom>,
        immutable: &mut FxHashSet<Atom>,
    ) {
        for item in &declaration.declarations {
            self.map_pattern_lexicals(&item.id, bindings);
            if super::super::is_immutable_binding_declaration(declaration.kind) {
                let mut names = Vec::new();
                super::super::early::collect_pattern_names(&item.id, &mut names);
                immutable.extend(names.iter().map(|name| self.owner.atom(name)));
            }
        }
    }

    pub(super) fn push_lexical_bindings_with_immutability(
        &mut self,
        bindings: FxHashMap<Atom, Atom>,
        immutable: FxHashSet<Atom>,
    ) {
        let kind = |atom| {
            if immutable.contains(atom) {
                LexicalBindingKind::Immutable
            } else {
                LexicalBindingKind::Mutable
            }
        };
        let kinds = bindings.keys().map(|atom| (*atom, kind(atom))).collect();
        self.enter_lexical_scope(LexicalScope {
            bindings,
            kinds,
            constants: Some(FxHashMap::default()),
            catch_parameter: false,
            with_depth: self.with_depth,
            capture_layer: None,
            slots: None,
        });
    }

    pub(super) fn enter_lexical_scope(&mut self, scope: LexicalScope) {
        self.lexical_scope_pushes += 1;
        self.lexical_scopes.push(scope);
    }

    pub(in crate::compile) fn push_function_name_binding(&mut self, name: Atom, binding: Atom) {
        self.enter_lexical_scope(LexicalScope {
            bindings: FxHashMap::from_iter([(name, binding)]),
            kinds: FxHashMap::from_iter([(name, LexicalBindingKind::FunctionName)]),
            constants: None,
            catch_parameter: false,
            with_depth: self.with_depth,
            capture_layer: None,
            slots: None,
        });
    }

    pub(in crate::compile) fn lexical_binding_kind(&self, atom: Atom) -> LexicalBindingKind {
        self.lexical_scopes
            .iter()
            .rev()
            .find_map(|scope| scope.kinds.get(&atom).copied())
            .unwrap_or(LexicalBindingKind::Mutable)
    }

    pub(super) fn lexical_scope_slots(&mut self) -> Vec<u16> {
        match self.lexical_scopes.len().checked_sub(1) {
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
            self.emit(Op::InitializeTdz, 0, 0, 0, u32::from(slot));
        }
    }

    pub(in crate::compile) fn pop_lexical_scope(&mut self) {
        self.lexical_scopes.pop();
    }

    pub(in crate::compile) fn push_lexical_scope(&mut self, body: &[Statement<'_>]) {
        let mut scope = FxHashMap::default();
        let mut immutable = FxHashSet::default();
        for statement in body {
            self.collect_lexical_binding(statement, &mut scope, &mut immutable);
        }
        self.push_immutable_lexical_bindings(scope, immutable);
        self.initialize_lexical_scope();
    }

    pub(in crate::compile) fn push_switch_lexical_scope(&mut self, cases: &[SwitchCase<'_>]) {
        let mut scope = FxHashMap::default();
        let mut immutable = FxHashSet::default();
        for statement in cases.iter().flat_map(|case| &case.consequent) {
            self.collect_lexical_binding(statement, &mut scope, &mut immutable);
        }
        self.push_immutable_lexical_bindings(scope, immutable);
        self.lexical_scopes
            .last_mut()
            .expect("switch lexical scope")
            .constants = None;
        self.initialize_lexical_scope();
    }

    pub(super) fn collect_lexical_binding(
        &mut self,
        statement: &Statement<'_>,
        scope: &mut FxHashMap<Atom, Atom>,
        immutable: &mut FxHashSet<Atom>,
    ) {
        match super::super::early::statement_without_labels(statement) {
            Statement::VariableDeclaration(declaration)
                if super::super::is_lexical_binding_declaration(declaration.kind) =>
            {
                self.map_declaration_lexicals(declaration, scope, immutable);
            }
            Statement::ClassDeclaration(class) => {
                if let Some(identifier) = &class.id {
                    let source = self.owner.atom(identifier.name.as_str());
                    let target =
                        self.hidden_local(&format!("\0quench:block-class:{}", identifier.name));
                    scope.insert(source, target);
                }
            }
            Statement::FunctionDeclaration(function) => {
                if let Some(identifier) = &function.id {
                    let source = self.owner.atom(identifier.name.as_str());
                    let target =
                        self.hidden_local(&format!("\0quench:block-function:{}", identifier.name));
                    scope.insert(source, target);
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
        let disposal_error = has_using.then(|| self.hidden_local("\0quench:using-error"));
        if has_using {
            self.push_disposal_scope();
            self.push_disposal_context();
        }
        self.push_lexical_scope(body);
        self.emit_hoisted(body);
        let disposal_body_start = self.code.len() as u32;
        self.statements(body);
        let disposal_body_end = self.code.len() as u32;
        self.lexical_scopes.pop();
        if let Some(error) = disposal_error {
            let context = self.finally_contexts.pop().expect("block disposal context");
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
        let mut scope = FxHashMap::default();
        let mut requires_initialization = false;
        if let Some(parameter) = &handler.param {
            match (&parameter.pattern, binding) {
                (BindingPattern::BindingIdentifier(identifier), Some(binding)) => {
                    scope.insert(self.owner.atom(identifier.name.as_str()), binding);
                }
                (pattern, _) => {
                    self.map_pattern_lexicals(pattern, &mut scope);
                    requires_initialization = true;
                }
            }
        }
        self.push_lexical_bindings(scope);
        // Annex B permits redeclaration only for a simple catch identifier. Marking the scope
        // changes its capture projection, so it counts as a fresh lexical state.
        self.lexical_scopes
            .last_mut()
            .expect("catch binding scope was just pushed")
            .catch_parameter = !requires_initialization;
        self.lexical_scope_pushes += 1;
        if requires_initialization {
            self.initialize_lexical_scope();
        }
    }

    pub(super) fn map_pattern_lexicals(
        &mut self,
        pattern: &BindingPattern<'_>,
        scope: &mut FxHashMap<Atom, Atom>,
    ) {
        match pattern {
            BindingPattern::BindingIdentifier(identifier) => {
                let atom = self.owner.atom(identifier.name.as_str());
                scope.entry(atom).or_insert_with(|| {
                    self.hidden_local(&format!(
                        "{}{}",
                        crate::bytecode::BLOCK_BINDING_MARKER,
                        identifier.name
                    ))
                });
            }
            BindingPattern::ObjectPattern(pattern) => {
                for property in &pattern.properties {
                    self.map_pattern_lexicals(&property.value, scope);
                }
                if let Some(rest) = &pattern.rest {
                    self.map_pattern_lexicals(&rest.argument, scope);
                }
            }
            BindingPattern::ArrayPattern(pattern) => {
                for element in pattern.elements.iter().flatten() {
                    self.map_pattern_lexicals(element, scope);
                }
                if let Some(rest) = &pattern.rest {
                    self.map_pattern_lexicals(&rest.argument, scope);
                }
            }
            BindingPattern::AssignmentPattern(pattern) => {
                self.map_pattern_lexicals(&pattern.left, scope)
            }
        }
    }
}
