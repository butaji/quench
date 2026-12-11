use super::*;
use crate::bitset::BitSet;

/// The one body of a statement that holds a single nested statement.
fn single_body<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s Statement<'a>> {
    match statement {
        Statement::WithStatement(item) => Some(&item.body),
        Statement::WhileStatement(item) => Some(&item.body),
        Statement::DoWhileStatement(item) => Some(&item.body),
        _ => None,
    }
}

/// The names a body declares as locals, collected in source order: the walk's own state and the
/// compiler it interns names through.
pub(super) struct LocalsWalk<'c, 'a, 'w> {
    pub(super) compiler: &'c mut Compiler<'a>,
    pub(super) output: &'w mut Vec<Atom>,
    pub(super) seen: &'w mut BitSet,
    pub(super) function_scope: &'w mut BitSet,
    pub(super) strict: bool,
    pub(super) implicit_arguments_binding: bool,
    pub(super) annex_b_collisions: &'w early::AnnexBCollisions,
}

impl LocalsWalk<'_, '_, '_> {
    pub(super) fn statements(&mut self, body: &[Statement<'_>], nested: bool) {
        for statement in body {
            self.statement(statement, nested);
        }
    }

    fn nested(&mut self, body: &[Statement<'_>]) {
        self.statements(body, true);
    }

    fn nested_one(&mut self, statement: &Statement<'_>) {
        self.nested(std::slice::from_ref(statement));
    }

    fn statement(&mut self, statement: &Statement<'_>, nested: bool) {
        let statement = super::super::early::statement_without_labels(statement);
        match statement {
            Statement::VariableDeclaration(_)
            | Statement::FunctionDeclaration(_)
            | Statement::ImportDeclaration(_)
            | Statement::ExportDeclaration(_)
            | Statement::ExportDefaultDeclaration(_)
            | Statement::ClassDeclaration(_) => self.declaring(statement, nested),
            _ => self.nesting(statement),
        }
    }

    /// The names a declaring statement binds in the body's scope.
    fn declaring(&mut self, statement: &Statement<'_>, nested: bool) {
        match statement {
            Statement::VariableDeclaration(declaration) => {
                let var = declaration.kind == VariableDeclarationKind::Var;
                self.declaration(declaration, !nested || var);
            }
            Statement::FunctionDeclaration(function) if self.hoists_function(function, nested) => {
                self.name(function.id.as_ref().map(|name| name.name.as_str()));
            }
            Statement::ImportDeclaration(_) => {
                for binding in super::super::module_import_bindings(std::slice::from_ref(statement))
                {
                    self.name(Some(&binding.local));
                }
            }
            Statement::ExportDeclaration(export) => self.export_declaration(&export.declaration),
            Statement::ExportDefaultDeclaration(export) => self.export_default(export),
            Statement::ClassDeclaration(class) if !nested => {
                self.name(class.id.as_ref().map(|name| name.name.as_str()));
            }
            _ => {}
        }
    }

    /// The names of the statements a nesting statement holds.
    fn nesting(&mut self, statement: &Statement<'_>) {
        if let Some(body) = single_body(statement) {
            self.nested_one(body);
            return;
        }
        match statement {
            Statement::BlockStatement(block) => self.nested(&block.body),
            Statement::IfStatement(item) => self.if_branches(item),
            Statement::ForStatement(item) => {
                if let Some(ForStatementInit::VariableDeclaration(declaration)) = &item.init {
                    self.declaration(
                        declaration,
                        declaration.kind == VariableDeclarationKind::Var,
                    );
                }
                self.nested_one(&item.body);
            }
            Statement::ForInStatement(item) => {
                self.loop_head(&item.left);
                self.nested_one(&item.body);
            }
            Statement::ForOfStatement(item) => {
                self.loop_head(&item.left);
                self.nested_one(&item.body);
            }
            Statement::SwitchStatement(item) => self.switch_cases(item),
            Statement::TryStatement(item) => self.try_statement(item),
            _ => {}
        }
    }

    /// Whether a function declaration binds its name here: a sloppy top-level one always does,
    /// and a nested one does unless it is `arguments` shadowed by the implicit binding or an
    /// Annex B function that does not hoist.
    fn hoists_function(&self, function: &Function<'_>, nested: bool) -> bool {
        let shadows_arguments = nested
            && self.implicit_arguments_binding
            && function
                .id
                .as_ref()
                .is_some_and(|identifier| identifier.name == "arguments");
        (!self.strict || !nested)
            && !shadows_arguments
            && (!nested
                || (super::super::early::annex_b_function_eligible(function)
                    && !self.annex_b_collisions.contains(function.span.start)))
    }

    fn export_declaration(&mut self, declaration: &Declaration<'_>) {
        match declaration {
            Declaration::VariableDeclaration(declaration) => {
                for item in &declaration.declarations {
                    self.pattern(&item.id, true);
                }
            }
            Declaration::FunctionDeclaration(function) => {
                self.name(function.id.as_ref().map(|name| name.name.as_str()));
            }
            Declaration::ClassDeclaration(class) => {
                self.name(class.id.as_ref().map(|name| name.name.as_str()));
            }
            _ => {}
        }
    }

    fn export_default(&mut self, export: &ExportDefaultDeclaration<'_>) {
        let has_default_binding = export.declaration.as_expression().is_some()
            || matches!(
                export.declaration,
                oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(_)
                    | oxc_ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(_)
            );
        if has_default_binding {
            let binding = super::super::module_default_binding(self.compiler.source);
            self.name(Some(&binding));
        }
        match &export.declaration {
            oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                self.name(function.id.as_ref().map(|name| name.name.as_str()));
            }
            oxc_ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                self.name(class.id.as_ref().map(|name| name.name.as_str()));
            }
            _ => {}
        }
    }

    fn if_branches(&mut self, item: &IfStatement<'_>) {
        self.nested_one(&item.consequent);
        if let Some(other) = &item.alternate {
            self.nested_one(other);
        }
    }

    fn loop_head(&mut self, left: &ForStatementLeft<'_>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = left {
            self.declaration(
                declaration,
                declaration.kind == VariableDeclarationKind::Var,
            );
        }
    }

    fn switch_cases(&mut self, item: &SwitchStatement<'_>) {
        for case in &item.cases {
            for statement in &case.consequent {
                let lexical = matches!(statement, Statement::VariableDeclaration(declaration)
                    if super::super::is_lexical_binding_declaration(declaration.kind));
                let hoisted_function = matches!(statement, Statement::FunctionDeclaration(function)
                    if self.strict || self.annex_b_collisions.contains(function.span.start));
                if !lexical && !hoisted_function {
                    self.nested_one(statement);
                }
            }
        }
    }

    fn try_statement(&mut self, item: &TryStatement<'_>) {
        self.nested(&item.block.body);
        if let Some(handler) = &item.handler {
            if let Some(parameter) = &handler.param {
                self.pattern(&parameter.pattern, false);
            }
            self.nested(&handler.body.body);
        }
        if let Some(finalizer) = &item.finalizer {
            self.nested(&finalizer.body);
        }
    }

    fn declaration(
        &mut self,
        declaration: &VariableDeclaration<'_>,
        belongs_to_function_scope: bool,
    ) {
        for item in &declaration.declarations {
            self.pattern(&item.id, belongs_to_function_scope);
        }
    }

    /// Declares a function or class name, when it has one, in the function's scope.
    fn name(&mut self, name: Option<&str>) {
        let Some(name) = name else {
            return;
        };
        let atom = self.compiler.atom(name);
        self.function_scope.insert_growing(atom as usize);
        if self.seen.insert_growing(atom as usize) {
            self.output.push(atom);
        }
    }

    fn pattern(&mut self, pattern: &BindingPattern<'_>, belongs_to_function_scope: bool) {
        let Self {
            compiler,
            output,
            seen,
            function_scope,
            ..
        } = self;
        super::super::early::pattern_names(pattern, &mut |name| {
            let atom = compiler.atom(name);
            if belongs_to_function_scope {
                function_scope.insert_growing(atom as usize);
            }
            if seen.insert_growing(atom as usize) {
                output.push(atom);
            }
        });
    }
}
