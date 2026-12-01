//! Statement compilation: loops.

use super::*;

impl FunctionCompiler<'_, '_> {
    pub(super) fn while_statement(&mut self, item: &WhileStatement<'_>) {
        self.while_statement_labeled(item, None);
    }

    pub(super) fn while_statement_labeled(
        &mut self,
        item: &WhileStatement<'_>,
        label: Option<Atom>,
    ) {
        self.clear_statement_completion();
        let head = self.code.len() as u32;
        let condition_end = self.loop_condition(&item.test);
        self.push_control(ControlKind::Loop, label);
        self.statement(&item.body);
        let control = self.controls.pop().unwrap();
        self.patch_edges(&control.continues, head);
        self.emit(Op::Jump, 0, 0, 0, head);
        let end = self.code.len() as u32;
        if let Some(edges) = condition_end {
            self.patch_edges(&edges, end);
        }
        self.patch_edges(&control.breaks, end);
        self.resolve_control_destinations(&control, end, Some(head));
    }

    pub(super) fn do_while_statement(&mut self, item: &DoWhileStatement<'_>) {
        self.do_while_statement_labeled(item, None);
    }

    pub(super) fn do_while_statement_labeled(
        &mut self,
        item: &DoWhileStatement<'_>,
        label: Option<Atom>,
    ) {
        self.clear_statement_completion();
        let head = self.code.len() as u32;
        self.push_control(ControlKind::Loop, label);
        self.statement(&item.body);
        let control = self.controls.pop().unwrap();
        let condition = self.code.len() as u32;
        self.patch_edges(&control.continues, condition);
        let end_edge = self.loop_condition(&item.test);
        self.emit(Op::Jump, 0, 0, 0, head);
        let end = self.code.len() as u32;
        if let Some(edges) = end_edge {
            self.patch_edges(&edges, end);
        }
        self.patch_edges(&control.breaks, end);
        self.resolve_control_destinations(&control, end, Some(condition));
    }

    pub(super) fn for_statement(&mut self, item: &ForStatement<'_>) {
        self.for_statement_labeled(item, None);
    }

    pub(super) fn for_statement_labeled(&mut self, item: &ForStatement<'_>, label: Option<Atom>) {
        self.clear_statement_completion();
        let disposal_error = matches!(
            item.init.as_ref(),
            Some(ForStatementInit::VariableDeclaration(declaration))
                if matches!(
                    declaration.kind,
                    VariableDeclarationKind::Using | VariableDeclarationKind::AwaitUsing
                )
        )
        .then(|| self.hidden_local("\0quench:for-using-error"));
        if disposal_error.is_some() {
            self.push_disposal_scope();
            self.push_disposal_context();
        }
        let start = self.code.len() as u32;
        let scoped = self.enter_loop_head_scope(item.init.as_ref());
        let per_iteration = matches!(item.init.as_ref(), Some(ForStatementInit::VariableDeclaration(declaration)) if declaration.kind == VariableDeclarationKind::Let)
            && super::super::iteration::for_loop_may_capture_bindings(
                item,
                self.iteration_call_only(),
            );
        self.for_initializer(item.init.as_ref());
        let cloned = if per_iteration {
            self.clone_lexical_environment()
        } else {
            None
        };
        let head = self.code.len() as u32;
        let condition_end = item
            .test
            .as_ref()
            .and_then(|test| self.loop_condition(test));
        self.push_control(ControlKind::Loop, label);
        let body_slots = self.iteration_body(&item.body, cloned);
        let control = self.controls.pop().unwrap();
        let update = self.code.len() as u32;
        self.patch_edges(&control.continues, update);
        if per_iteration {
            self.clone_lexical_iteration_environment(&body_slots);
        }
        if let Some(expression) = &item.update {
            self.effect_expression(expression);
        }
        self.emit(Op::Jump, 0, 0, 0, head);
        let end = self.code.len() as u32;
        if let Some(edges) = condition_end {
            self.patch_edges(&edges, end);
        }
        self.patch_edges(&control.breaks, end);
        self.resolve_control_destinations(&control, end, Some(update));
        if scoped {
            self.lexical_scopes.pop();
        }
        if let Some(error_atom) = disposal_error {
            let context = self.finally_contexts.pop().expect("for disposal context");
            self.emit_disposal_scope_exit(start, end, error_atom, Some(context));
            self.pop_disposal_scope();
        }
    }

    /// Opens the lexical scope of a `for` head's `let`, `const`, `using` or `await using`
    /// declaration, binding its names; reports whether it opened one.
    fn enter_loop_head_scope(&mut self, init: Option<&ForStatementInit<'_>>) -> bool {
        match init {
            Some(ForStatementInit::VariableDeclaration(declaration))
                if super::super::super::is_lexical_binding_declaration(declaration.kind) =>
            {
                let mut scope = FxHashMap::default();
                let mut immutable = FxHashSet::default();
                self.map_declaration_lexicals(declaration, &mut scope, &mut immutable);
                self.push_immutable_lexical_bindings(scope, immutable);
                self.initialize_lexical_scope();
                true
            }
            _ => false,
        }
    }

    pub(super) fn for_initializer(&mut self, init: Option<&ForStatementInit<'_>>) {
        let Some(init) = init else { return };
        if let ForStatementInit::VariableDeclaration(value) = init {
            self.variables(value);
        } else if let Some(value) = init.as_expression() {
            self.expression(value);
        }
    }
}
