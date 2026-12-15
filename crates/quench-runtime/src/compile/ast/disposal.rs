use super::*;

/// Whether a declaration's bindings are disposed when their scope exits (`using`, `await using`).
pub(super) fn disposes(kind: VariableDeclarationKind) -> bool {
    matches!(
        kind,
        VariableDeclarationKind::Using | VariableDeclarationKind::AwaitUsing
    )
}

impl FunctionCompiler<'_, '_> {
    pub(crate) fn function_body_statements(&mut self, body: &[Statement<'_>]) {
        let has_using = Self::has_using_declarations(body);
        if has_using {
            self.push_disposal_context();
        }
        let start = self.code.len() as u32;
        self.statements(body);
        let end = self.code.len() as u32;
        let context = has_using.then(|| {
            self.pending
                .finally_contexts
                .pop()
                .expect("function disposal context")
        });
        self.emit_function_disposal_scope_exit(start, end, context);
    }

    pub(super) fn has_using_declarations(body: &[Statement<'_>]) -> bool {
        body.iter().any(|statement| {
            matches!(statement, Statement::VariableDeclaration(declaration)
                if matches!(declaration.kind, VariableDeclarationKind::Using | VariableDeclarationKind::AwaitUsing))
        })
    }

    pub(super) fn push_disposal_context(&mut self) {
        let return_atom = self.frame_temporary("using-return");
        self.push_finally_context(return_atom);
    }

    pub(super) fn push_disposal_scope(&mut self) {
        self.bookkeeping
            .disposal_scopes
            .push(DisposalScope::default());
    }

    pub(super) fn pop_disposal_scope(&mut self) {
        self.bookkeeping.disposal_scopes.pop();
    }

    pub(super) fn has_disposal_stack(&self) -> bool {
        self.bookkeeping
            .disposal_scopes
            .last()
            .is_some_and(|scope| scope.stack.is_some())
    }

    /// The return path of a finally context: disposes the scopes, returns the context's value,
    /// and is entered by the context's return edges. Yields its position.
    fn emit_disposal_return_path(&mut self, context: &FinallyContext) -> u32 {
        let target = self.code.len() as u32;
        self.emit_disposal();
        let value = self.load_atom(context.return_atom);
        self.emit_return(value);
        self.patch_edges(&context.return_edges, target);
        target
    }

    pub(super) fn emit_disposal_scope_exit(
        &mut self,
        start: u32,
        end: u32,
        error: Atom,
        context: Option<FinallyContext>,
    ) {
        let (stack_atom, asynchronous) = self
            .bookkeeping
            .disposal_scopes
            .last()
            .and_then(|scope| scope.stack.map(|stack| (stack, scope.asynchronous)))
            .expect("disposal handler has a stack local");
        self.emit_disposal();
        let normal_exit = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let exceptional_target = self.code.len() as u32;
        self.emit_throwing_disposal(stack_atom, error, asynchronous);
        let return_target = context
            .as_ref()
            .map(|context| self.emit_disposal_return_path(context));
        if let Some(context) = &context {
            self.emit_abrupt_paths(context, Span::default(), |this| this.emit_disposal());
        }
        let end_target = self.code.len() as u32;
        self.patch_instruction(normal_exit, end_target);
        self.push_disposal_handler(
            (start, end),
            exceptional_target,
            error,
            return_target,
            context,
        );
    }

    /// Pushes the handler of a disposal scope over `range`: a throw goes to `target` with `error`
    /// as its value, and a return goes through the `context`'s return path at `return_target`.
    fn push_disposal_handler(
        &mut self,
        range: (u32, u32),
        target: u32,
        error: Atom,
        return_target: Option<u32>,
        context: Option<FinallyContext>,
    ) {
        let slot = self
            .local_slot(error)
            .map(crate::bytecode::ThrownValueSlot::Local);
        let return_slot = context.and_then(|context| self.local_slot(context.return_atom));
        self.records.handlers.push(crate::bytecode::Handler {
            start: range.0,
            end: range.1,
            target,
            slot,
            return_target,
            return_slot,
            with_depth: self.with_depth,
        });
    }

    /// Disposes the stack in `stack_atom` with the thrown `error` as completion, if it was
    /// initialized, then rethrows `error`.
    fn emit_throwing_disposal(&mut self, stack_atom: Atom, error: Atom, asynchronous: bool) {
        let original_error = self.load_atom(error);
        let stack = self.load_atom(stack_atom);
        let skip_uninitialized_stack = self.emit(
            Op::JumpFalse,
            stack,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.emit_disposal_with_completion(stack, original_error, asynchronous);
        self.patch(skip_uninitialized_stack);
        self.emit(
            Op::Throw,
            original_error,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
    }

    fn emit_disposal_with_completion(
        &mut self,
        stack: Register,
        completion: Register,
        asynchronous: bool,
    ) {
        let method = if asynchronous {
            "\0quench:disposeAsyncWithCompletion"
        } else {
            "\0quench:disposeWithCompletion"
        };
        let method_atom = self.owner.atom(method);
        let cache = self.owner.cache_site();
        let site = self.owner.sites.method_sites.len() as u32;
        self.owner
            .sites
            .method_sites
            .push((method_atom, cache, vec![completion], None));
        let result = self.reg();
        self.emit(Op::CallMethod, result, stack, Register::from_raw(0), site);
        if asynchronous {
            let awaited = self.reg();
            self.emit(Op::Await, awaited, result, Register::from_raw(0), 0);
        }
    }

    pub(crate) fn emit_function_disposal_scope_exit(
        &mut self,
        start: u32,
        end: u32,
        context: Option<FinallyContext>,
    ) -> bool {
        if !self.has_disposal_stack() {
            return false;
        }
        let error = self.hidden_local("\0quench:function-using-error");
        self.emit_disposal_scope_exit(start, end, error, context);
        self.pop_disposal_scope();
        true
    }

    pub(super) fn ensure_disposable_stack(&mut self, asynchronous: bool) -> Register {
        let scope = self
            .bookkeeping
            .disposal_scopes
            .last_mut()
            .expect("function disposal scope is present");
        scope.asynchronous |= asynchronous;
        if let Some(atom) = scope.stack {
            return self.load_atom(atom);
        }
        let atom = self.hidden_local("\0quench:disposable-stack");
        self.bookkeeping
            .disposal_scopes
            .last_mut()
            .expect("function disposal scope is present")
            .stack = Some(atom);
        let constructor = self.load_name(crate::bytecode::INTRINSIC_DISPOSABLE_STACK_BINDING);
        let stack = self.reg();
        self.emit(Op::Construct, stack, constructor, Register::from_raw(0), 0);
        self.store_atom(atom, stack);
        self.load_atom(atom)
    }

    pub(crate) fn emit_disposal(&mut self) {
        let Some(scope) = self.bookkeeping.disposal_scopes.last_mut() else {
            return;
        };
        let Some(atom) = scope.stack else {
            return;
        };
        let asynchronous = scope.asynchronous;
        let stack = self.load_atom(atom);
        let skip_uninitialized_stack = self.emit(
            Op::JumpFalse,
            stack,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let method_atom = self.owner.atom(if asynchronous {
            "disposeAsync"
        } else {
            "dispose"
        });
        let cache = self.owner.cache_site();
        let site = self.owner.sites.method_sites.len() as u32;
        self.owner
            .sites
            .method_sites
            .push((method_atom, cache, Vec::new(), None));
        let result = self.reg();
        self.emit(Op::CallMethod, result, stack, Register::from_raw(0), site);
        if asynchronous {
            let awaited = self.reg();
            self.emit(Op::Await, awaited, result, Register::from_raw(0), 0);
        }
        self.patch(skip_uninitialized_stack);
    }

    pub(super) fn call_disposable_method(
        &mut self,
        stack: Register,
        name: &str,
        value: Register,
    ) -> Register {
        let atom = self.owner.atom(name);
        let cache = self.owner.cache_site();
        let site = self.owner.sites.method_sites.len() as u32;
        self.owner
            .sites
            .method_sites
            .push((atom, cache, vec![value], None));
        let result = self.reg();
        self.emit(Op::CallMethod, result, stack, Register::from_raw(0), site);
        result
    }
}
