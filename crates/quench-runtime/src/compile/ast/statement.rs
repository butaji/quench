use super::*;
use crate::bytecode::ConditionCompiler;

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

    /// The declarations and module items a statement compiles to; other statements go to `flow_statement`.
    fn statement_at_current_position(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::EmptyStatement(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_) => {}
            Statement::FunctionDeclaration(function) => {
                self.annex_b_function_declaration(function);
            }
            Statement::ExportDeclaration(item) => self.export_declaration(item),
            Statement::ExportNamedDeclaration(_)
            | Statement::ExportFromDeclaration(_)
            | Statement::ExportAllDeclaration(_) => {}
            Statement::ExportDefaultDeclaration(item) => self.export_default_declaration(item),
            Statement::ImportDeclaration(item) => self.import_declaration(item),
            Statement::ClassDeclaration(item) => {
                self.class_declaration(item);
            }
            Statement::VariableDeclaration(item) => self.variables(item),
            _ => self.flow_statement(statement),
        }
    }

    /// The statements that run an expression or transfer control through a block, branch or exit.
    fn flow_statement(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::ExpressionStatement(item) => self.expression_statement(item),
            Statement::BlockStatement(block) => self.scoped_statements(&block.body),
            Statement::ReturnStatement(item) => self.return_statement(item),
            Statement::IfStatement(item) => self.if_statement(item),
            Statement::ThrowStatement(item) => {
                let value = self.expression(&item.argument);
                self.emit(
                    Op::Throw,
                    value,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    0,
                );
            }
            Statement::DebuggerStatement(_) => {}
            Statement::TryStatement(item) => self.try_statement(item),
            Statement::WithStatement(item) => self.with_statement(item),
            _ => self.loop_statement(statement),
        }
    }

    fn loop_statement(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::WhileStatement(item) => {
                self.looping(|this| this.while_statement_labeled(item, None))
            }
            Statement::DoWhileStatement(item) => {
                self.looping(|this| this.do_while_statement_labeled(item, None))
            }
            Statement::ForStatement(item) => {
                self.looping(|this| this.for_statement_labeled(item, None))
            }
            Statement::ForInStatement(item) => {
                self.looping(|this| this.for_in_statement_labeled(item, None))
            }
            Statement::ForOfStatement(item) => {
                self.looping(|this| this.for_of_statement_labeled(item, None))
            }
            _ => self.jump_statement(statement),
        }
    }

    fn jump_statement(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::SwitchStatement(item) => self.switch_statement(item),
            Statement::BreakStatement(item) => self.break_statement(item),
            Statement::ContinueStatement(item) => self.continue_statement(item),
            Statement::LabeledStatement(item) => self.labeled_statement(item),
            _ => self.owner.reject(
                statement.span(),
                "statement is outside the supported subset",
            ),
        }
    }

    /// A function declaration in a block of sloppy code also assigns the function-scope binding of its name (Annex B).
    fn annex_b_function_declaration(&mut self, function: &oxc_ast::ast::Function<'_>) {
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

    fn export_declaration(&mut self, item: &oxc_ast::ast::ExportDeclaration<'_>) {
        match &item.declaration {
            Declaration::VariableDeclaration(declaration) => self.variables(declaration),
            Declaration::ClassDeclaration(declaration) => {
                self.class_declaration(declaration);
            }
            Declaration::FunctionDeclaration(_) => {}
            _ => self.owner.reject(
                item.span,
                "export declaration is outside the supported subset",
            ),
        }
    }

    /// An import is a no-op except for the phases the subset does not compile (`import defer`, `import source`).
    fn import_declaration(&mut self, item: &oxc_ast::ast::ImportDeclaration<'_>) {
        if item.phase.is_none() {
            return;
        }
        if matches!(item.phase, Some(ImportPhase::Defer))
            && item.specifiers.as_ref().is_some_and(|specifiers| {
                specifiers.iter().all(|specifier| {
                    matches!(
                        specifier,
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(_)
                    )
                })
            })
        {
            return;
        }
        if matches!(item.phase, Some(ImportPhase::Source)) {
            return;
        }
        self.owner.reject(
            item.span,
            "deferred and source imports are outside the supported subset",
        );
    }

    fn export_default_declaration(&mut self, item: &oxc_ast::ast::ExportDefaultDeclaration<'_>) {
        match &item.declaration {
            oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(_) => {}
            oxc_ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                self.export_default_class(class);
            }
            _ => self.export_default_expression(item),
        }
    }

    /// `export default class`: the class is bound under its own name, and the module's default binding holds it.
    fn export_default_class(&mut self, class: &oxc_ast::ast::Class<'_>) {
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

    /// `export default <expression>`: an anonymous function is named `default`.
    fn export_default_expression(&mut self, item: &oxc_ast::ast::ExportDefaultDeclaration<'_>) {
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

    fn expression_statement(&mut self, item: &oxc_ast::ast::ExpressionStatement<'_>) {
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

    fn variables(&mut self, declaration: &VariableDeclaration<'_>) {
        if super::disposal::disposes(declaration.kind) {
            self.using_variables(declaration);
            return;
        }
        for item in &declaration.declarations {
            self.variable_declarator(declaration.kind, item);
        }
    }

    /// `using` and `await using`: each value is registered with the scope's disposable stack
    /// and bound to its pattern.
    fn using_variables(&mut self, declaration: &VariableDeclaration<'_>) {
        let asynchronous = declaration.kind == VariableDeclarationKind::AwaitUsing;
        if asynchronous && !self.kind.is_async() {
            self.owner
                .reject(declaration.span, "await using requires an async function");
            return;
        }
        let stack = self.ensure_disposable_stack(asynchronous);
        let method = if asynchronous { "useAsync" } else { "use" };
        for item in &declaration.declarations {
            let value = if let Some(init) = &item.init {
                self.initializer_value(init, &item.id)
            } else {
                self.literal(Constant::Undefined)
            };
            let registered = self.call_disposable_method(stack, method, value);
            self.bind_pattern(&item.id, registered);
        }
    }

    fn variable_declarator(
        &mut self,
        kind: VariableDeclarationKind,
        item: &oxc_ast::ast::VariableDeclarator<'_>,
    ) {
        // The alias's reads read `arguments` itself (`arguments_alias`).
        if let BindingPattern::BindingIdentifier(name) = &item.id
            && self.modes.arguments_alias.as_deref() == Some(name.name.as_str())
        {
            return;
        }
        if let Some(init) = &item.init {
            let reference = (kind == VariableDeclarationKind::Var
                && self.with_depth != self.modes.inherited_with_depth)
                .then(|| self.resolve_binding_pattern(&item.id))
                .flatten();
            let value = self.initializer_value(init, &item.id);
            self.bind_pattern_with_reference(&item.id, value, reference);
            self.record_static_constant(kind, &item.id, init);
        } else if kind == VariableDeclarationKind::Let {
            // `let x;` initializes the binding to undefined at this point.
            // Leaving the slot in its hoisted TDZ state makes later
            // expressions (including computed class keys) observe a
            // spurious ReferenceError.
            let value = self.literal(Constant::Undefined);
            self.bind_pattern(&item.id, value);
        }
    }

    /// Whether the TypeScript annotation of this function's local `name` declares an array of
    /// Numbers alone (`DeclaredTypes::declared_local_elements`).
    fn declares_number_elements(&self, name: &str) -> bool {
        let numbers = crate::typed_ir::Languages::of(crate::ValueType::Number).bits();
        self.bookkeeping.declared_key.and_then(|key| {
            self.owner
                .script
                .declared_types
                .declared_local_elements(key, name)
        }) == Some(numbers)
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
        self.emit(
            Op::MakeArray,
            dst,
            Register::from_raw(1),
            Register::from_raw(0),
            0,
        );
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
            let end = self.emit(
                Op::Jump,
                Register::from_raw(0),
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            );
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
                self.pop_lexical_scope();
            }
            _ => self.statement(statement),
        }
    }
}
