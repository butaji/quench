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
        self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            head,
        );
        let end = self.code.len() as u32;
        if let Some(edges) = condition_end {
            self.patch_edges(&edges.iter().map(|&pc| usize::from(pc)).collect::<Vec<_>>(), end);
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
        self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            head,
        );
        let end = self.code.len() as u32;
        if let Some(edges) = end_edge {
            self.patch_edges(&edges.iter().map(|&pc| usize::from(pc)).collect::<Vec<_>>(), end);
        }
        self.patch_edges(&control.breaks, end);
        self.resolve_control_destinations(&control, end, Some(condition));
    }

    pub(super) fn for_statement(&mut self, item: &ForStatement<'_>) {
        self.for_statement_labeled(item, None);
    }

    pub(super) fn for_statement_labeled(&mut self, item: &ForStatement<'_>, label: Option<Atom>) {
        self.clear_statement_completion();
        let disposal_error = self.open_for_disposal(item.init.as_ref());
        let start = self.code.len() as u32;
        let scoped = self.enter_loop_head_scope(item.init.as_ref());
        let per_iteration = self.copies_head_bindings(item);
        self.for_initializer(item.init.as_ref());
        let cloned = per_iteration
            .then(|| self.clone_lexical_environment())
            .flatten();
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
        self.emit_jump_to(head);
        let end = self.code.len() as u32;
        if let Some(edges) = condition_end {
            self.patch_edges(&edges.iter().map(|&pc| usize::from(pc)).collect::<Vec<_>>(), end);
        }
        self.patch_edges(&control.breaks, end);
        self.resolve_control_destinations(&control, end, Some(update));
        self.leave_for_head(scoped, disposal_error, start, end);
    }

    /// Leaves the head of a `for` loop that ended at `end`: its lexical scope closes, and a `using`
    /// head disposes its resource, whose error is in `disposal_error`.
    fn leave_for_head(&mut self, scoped: bool, disposal_error: Option<Atom>, start: u32, end: u32) {
        if scoped {
            self.pop_lexical_scope();
        }
        if let Some(error_atom) = disposal_error {
            self.close_for_disposal(error_atom, start, end);
        }
    }

    /// Opens the disposal scope and context of a `for` head declared `using` or `await using`,
    /// returning the hidden local its error is caught in.
    fn open_for_disposal(&mut self, init: Option<&ForStatementInit<'_>>) -> Option<Atom> {
        let using = matches!(init, Some(ForStatementInit::VariableDeclaration(declaration))
            if super::super::disposal::disposes(declaration.kind));
        using.then(|| {
            let error_atom = self.frame_temporary("for-using-error");
            self.push_disposal_scope();
            self.push_disposal_context();
            error_atom
        })
    }

    /// Ends the disposal of a `for` head opened by `open_for_disposal`, which covers `start..end`.
    fn close_for_disposal(&mut self, error_atom: Atom, start: u32, end: u32) {
        let context = self
            .pending
            .finally_contexts
            .pop()
            .expect("for disposal context");
        self.emit_disposal_scope_exit(start, end, error_atom, Some(context));
        self.pop_disposal_scope();
    }

    /// Whether the loop's `let` head gets a copy of its bindings for each iteration: only when a
    /// closure of the loop may outlive the iteration that captured them.
    fn copies_head_bindings(&self, item: &ForStatement<'_>) -> bool {
        matches!(item.init.as_ref(), Some(ForStatementInit::VariableDeclaration(declaration))
            if declaration.kind == VariableDeclarationKind::Let)
            && super::super::iteration::for_loop_may_capture_bindings(
                item,
                self.iteration_call_only(),
            )
    }

    /// Opens the lexical scope of a `for` head's `let`, `const`, `using` or `await using`
    /// declaration, binding its names; reports whether it opened one.
    fn enter_loop_head_scope(&mut self, init: Option<&ForStatementInit<'_>>) -> bool {
        match init {
            Some(ForStatementInit::VariableDeclaration(declaration))
                if super::super::super::is_lexical_binding_declaration(declaration.kind) =>
            {
                self.push_declaration_lexical_scope(declaration);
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
