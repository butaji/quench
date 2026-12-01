use super::*;

mod jumps_and_labels;
mod loops;
mod return_and_exits;
mod switch_lowering;

impl FunctionCompiler<'_, '_> {
    pub(crate) fn statements(&mut self, body: &[Statement<'_>]) {
        for statement in body {
            self.statement(statement);
        }
    }

    /// Compiles `statement`, then frees its temporaries: nothing after a statement reads a
    /// register it allocated, wherever it stands (a list, an `if` branch, a loop body), and a
    /// construct reading registers across its body holds them (`with_registers_held`). So
    /// the branches of an `if` chain share one run of registers.
    pub(super) fn statement(&mut self, statement: &Statement<'_>) {
        let previous = self
            .current_source_position
            .replace(self.owner.source_offset(statement.span().start));
        self.statement_at_current_position(statement);
        self.current_source_position = previous;
        self.release_temporaries();
    }

    fn statement_at_current_position(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::EmptyStatement(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_) => {}
            Statement::FunctionDeclaration(function) => {
                if !self.strict
                    && super::early::annex_b_function_eligible(function)
                    && let Some(identifier) = &function.id
                {
                    let atom = self.owner.atom(identifier.name.as_str());
                    if self.active_lexical_binding(atom).is_some()
                        && self.annex_b_outer_binding_allowed(atom, function.span.start)
                    {
                        let value = self.load_atom(atom);
                        self.store_annex_b_outer(atom, value, function.span.start);
                    }
                }
            }
            Statement::ExportDeclaration(item) => match &item.declaration {
                Declaration::VariableDeclaration(declaration) => self.variables(declaration),
                Declaration::ClassDeclaration(declaration) => {
                    self.class_declaration(declaration);
                }
                Declaration::FunctionDeclaration(_) => {}
                _ => self.owner.reject(
                    item.span,
                    "export declaration is outside the supported subset",
                ),
            },
            Statement::ExportNamedDeclaration(_)
            | Statement::ExportFromDeclaration(_)
            | Statement::ExportAllDeclaration(_) => {}
            Statement::ImportDeclaration(item) if item.phase.is_none() => {}
            Statement::ImportDeclaration(item)
                if matches!(item.phase, Some(ImportPhase::Defer))
                    && item.specifiers.as_ref().is_some_and(|specifiers| {
                        specifiers.iter().all(|specifier| {
                            matches!(
                                specifier,
                                ImportDeclarationSpecifier::ImportNamespaceSpecifier(_)
                            )
                        })
                    }) => {}
            Statement::ImportDeclaration(item)
                if matches!(item.phase, Some(ImportPhase::Source)) => {}
            Statement::ImportDeclaration(item) => self.owner.reject(
                item.span,
                "deferred and source imports are outside the supported subset",
            ),
            Statement::ExportDefaultDeclaration(item) => match &item.declaration {
                oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(_) => {}
                oxc_ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                    let value = match class.id.as_ref() {
                        Some(identifier) => {
                            let value = self.class_expression(class);
                            let atom = self.owner.atom(identifier.name.as_str());
                            self.store_atom_with_initialization(atom, value, true);
                            value
                        }
                        None => self.named_class_expression(class, "default"),
                    };
                    let binding = super::super::module_default_binding(self.owner.source);
                    let atom = self.owner.atom(&binding);
                    self.store_atom_with_initialization(atom, value, true);
                }
                _ => {
                    if let Some(expression) = item.declaration.as_expression() {
                        let value = self.expression(expression);
                        if Self::anonymous_function_definition(expression) {
                            let name = self.owner.atom("default");
                            self.emit_function_name(value, name);
                        }
                        let binding = super::super::module_default_binding(self.owner.source);
                        let atom = self.owner.atom(&binding);
                        self.store_atom_with_initialization(atom, value, true);
                    } else {
                        self.owner.reject(
                            item.span,
                            "default class exports are outside the supported subset",
                        );
                    }
                }
            },
            Statement::ClassDeclaration(item) => {
                self.class_declaration(item);
            }
            Statement::ExpressionStatement(item) => {
                // A host wrapper is a script of one function expression, which the host
                // calls as soon as the script runs.
                if self.function_id == crate::vm::ROOT_FUNCTION_ID
                    && matches!(
                        item.expression.without_parentheses(),
                        Expression::FunctionExpression(_)
                    )
                {
                    self.owner.note_invoked_callee(&item.expression);
                }
                let value = if matches!(
                    self.statement_completion,
                    StatementCompletion::Ignored | StatementCompletion::Suppress(_)
                ) {
                    self.effect_expression(&item.expression)
                } else {
                    self.expression(&item.expression)
                };
                self.record_statement_completion(value);
            }
            Statement::BlockStatement(block) => self.scoped_statements(&block.body),
            Statement::VariableDeclaration(item) => self.variables(item),
            Statement::ReturnStatement(item) => self.return_statement(item),
            Statement::IfStatement(item) => self.if_statement(item),
            Statement::WhileStatement(item) => self.looping(|this| this.while_statement(item)),
            Statement::DoWhileStatement(item) => self.looping(|this| this.do_while_statement(item)),
            Statement::ForStatement(item) => self.looping(|this| this.for_statement(item)),
            Statement::ForInStatement(item) => self.looping(|this| this.for_in_statement(item)),
            Statement::ForOfStatement(item) => self.looping(|this| this.for_of_statement(item)),
            Statement::SwitchStatement(item) => self.switch_statement(item),
            Statement::BreakStatement(item) => self.break_statement(item),
            Statement::ContinueStatement(item) => self.continue_statement(item),
            Statement::LabeledStatement(item) => self.labeled_statement(item),
            Statement::ThrowStatement(item) => {
                let value = self.expression(&item.argument);
                self.emit(Op::Throw, value, 0, 0, 0);
            }
            Statement::DebuggerStatement(_) => {}
            Statement::TryStatement(item) => self.try_statement(item),
            Statement::WithStatement(item) => self.with_statement(item),
            _ => self.owner.reject(
                statement.span(),
                "statement is outside the supported subset",
            ),
        }
    }

    fn variables(&mut self, declaration: &VariableDeclaration<'_>) {
        if super::disposal::disposes(declaration.kind) {
            if declaration.kind == VariableDeclarationKind::AwaitUsing && !self.async_function {
                self.owner
                    .reject(declaration.span, "await using requires an async function");
                return;
            }
            let stack = self
                .ensure_disposable_stack(declaration.kind == VariableDeclarationKind::AwaitUsing);
            for item in &declaration.declarations {
                let value = if let Some(init) = &item.init {
                    self.initializer_value(init, &item.id)
                } else {
                    self.literal(Constant::Undefined)
                };
                let method = if declaration.kind == VariableDeclarationKind::AwaitUsing {
                    "useAsync"
                } else {
                    "use"
                };
                let registered = self.call_disposable_method(stack, method, value);
                self.bind_pattern(&item.id, registered);
            }
            return;
        }
        for item in &declaration.declarations {
            // The alias's reads read `arguments` itself (`arguments_alias`).
            if let BindingPattern::BindingIdentifier(name) = &item.id
                && self.arguments_alias.as_deref() == Some(name.name.as_str())
            {
                continue;
            }
            if let Some(init) = &item.init {
                let reference = (declaration.kind == VariableDeclarationKind::Var
                    && self.with_depth != self.inherited_with_depth)
                    .then(|| self.resolve_binding_pattern(&item.id))
                    .flatten();
                let value = self.initializer_value(init, &item.id);
                self.bind_pattern_with_reference(&item.id, value, reference);
                self.record_static_constant(declaration.kind, &item.id, init);
            } else if declaration.kind == VariableDeclarationKind::Let {
                // `let x;` initializes the binding to undefined at this point.
                // Leaving the slot in its hoisted TDZ state makes later
                // expressions (including computed class keys) observe a
                // spurious ReferenceError.
                let value = self.literal(Constant::Undefined);
                self.bind_pattern(&item.id, value);
            }
        }
    }

    /// Whether the TypeScript annotation of this function's local `name` declares an array of
    /// Numbers alone (`DeclaredTypes::declared_local_elements`).
    fn declares_number_elements(&self, name: &str) -> bool {
        let numbers = crate::typed_ir::Languages::of(crate::ValueType::Number).bits();
        self.declared_key
            .and_then(|key| self.owner.declared_types.declared_local_elements(key, name))
            == Some(numbers)
    }

    pub(super) fn initializer_value(
        &mut self,
        initializer: &Expression<'_>,
        binding: &BindingPattern<'_>,
    ) -> Register {
        let value = match (initializer, binding) {
            (Expression::ClassExpression(class), BindingPattern::BindingIdentifier(identifier))
                if class.id.is_none() =>
            {
                self.named_class_expression(class, identifier.name.as_str())
            }
            (Expression::ArrayExpression(array), BindingPattern::BindingIdentifier(identifier))
                if array.elements.is_empty()
                    && self.declares_number_elements(identifier.name.as_str()) =>
            {
                self.make_number_array()
            }
            _ => {
                let debug_name = if !Self::anonymous_function_definition(initializer) {
                    if let BindingPattern::BindingIdentifier(identifier) = binding {
                        Some(self.owner.atom(identifier.name.as_str()))
                    } else {
                        None
                    }
                } else {
                    None
                };
                self.expression_with_debug_name(initializer, debug_name)
            }
        };
        self.name_anonymous_function(initializer, binding, value);
        value
    }

    /// An empty array whose elements are numbers: its `MakeArray` starts with a double backing.
    fn make_number_array(&mut self) -> Register {
        // `MakeArray`'s flag: the array starts with a double backing (`Vm::make_array`).
        let dst = self.reg();
        self.emit(Op::MakeArray, dst, 1, 0, 0);
        dst
    }

    /// Names `value`, the anonymous function `initializer` evaluates to, after the `binding` it initializes.
    fn name_anonymous_function(
        &mut self,
        initializer: &Expression<'_>,
        binding: &BindingPattern<'_>,
        value: Register,
    ) {
        if Self::anonymous_function_definition(initializer)
            && let BindingPattern::BindingIdentifier(identifier) = binding
        {
            let name = self.owner.atom(identifier.name.as_str());
            self.emit_function_name(value, name);
        }
    }

    fn if_statement(&mut self, item: &IfStatement<'_>) {
        self.clear_statement_completion();
        let alternate = self.condition(&item.test);
        self.annex_b_statement(&item.consequent);
        if let Some(other) = &item.alternate {
            let end = self.emit(Op::Jump, 0, 0, 0, 0);
            self.patch_exits(&alternate);
            self.annex_b_statement(other);
            self.patch(end);
        } else {
            self.patch_exits(&alternate);
        }
    }

    fn annex_b_statement(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::FunctionDeclaration(_) if !self.strict => {
                let declaration = std::slice::from_ref(statement);
                self.push_lexical_scope(declaration);
                self.emit_hoisted(declaration);
                self.statement(statement);
                self.lexical_scopes.pop();
            }
            _ => self.statement(statement),
        }
    }
}
