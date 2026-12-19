use super::*;

impl<'a> Compiler<'a> {
    /// A method of an object literal, compiled from its syntax and `context`.
    pub(super) fn compile_replayable_object_method(
        &mut self,
        function: &oxc_ast::ast::Function<'_>,
        mut context: replay::ObjectMethodContext,
    ) -> u32 {
        // A class method's chunk compiles it as an object literal's (`ChunkText::of`).
        self.adopt_outer_method(&mut context);
        if self.replays.replayable_source {
            context.scopes = context.scopes.recording();
        }
        let entry = self.cursors();
        let private_names = (self.private_name_references, self.private_name_ids.len());
        let params = FunctionCompiler::params_from_formals(&function.params, self);
        let body = function
            .body
            .as_ref()
            .map_or(&[][..], |body| body.statements.as_slice());
        let options = self.object_method_options(function, &context);
        let id = self.compile_function(
            None,
            &params,
            FunctionBody::Statements(body),
            &context.scopes,
            Some(context.parent),
            options,
        );
        context.scopes = context.scopes.into_memo();
        self.record_replay_call(
            id,
            entry,
            private_names,
            replay::ReplayCall::ObjectMethod(context),
        );
        id
    }

    /// The options of an object literal's method `function`, compiled in `context`: a method
    /// that is not constructible, with its `super` home object.
    pub(super) fn object_method_options<'f>(
        &self,
        function: &'f oxc_ast::ast::Function<'_>,
        context: &replay::ObjectMethodContext,
    ) -> FunctionOptions<'f> {
        FunctionOptions {
            defaults: Some(&function.params),
            source_span: self.source_span(context.property_span),
            kind: FunctionKind::Method(Body::of(function.r#async, function.generator)),
            with_depth: context.with_depth,
            prototype_unobservable: false,
            super_home: true,
            super_home_atom: Some(context.home_atom),
            strictness: Strictness::of(Self::function_is_strict(
                context.inherited_strict,
                function,
            )),
            ..FunctionOptions::default()
        }
    }

    /// Whether `function` is strict: inherited strict, or its body opens with a `"use strict"` directive.
    pub(super) fn function_is_strict(
        inherited: bool,
        function: &oxc_ast::ast::Function<'_>,
    ) -> bool {
        inherited
            || function.body.as_ref().is_some_and(|body| {
                body.directives
                    .iter()
                    .any(|directive| directive.directive == "use strict")
            })
    }

    /// A class's method, getter or setter, compiled from its syntax and `context`.
    pub(super) fn compile_replayable_class_method(
        &mut self,
        method: &oxc_ast::ast::MethodDefinition<'_>,
        mut context: replay::ClassMethodContext,
    ) -> u32 {
        if self.replays.replayable_source {
            context.scopes = context.scopes.recording();
        }
        let entry = self.cursors();
        let private_names = (self.private_name_references, self.private_name_ids.len());
        let released = lazy_bodies::is_released_method(method);
        let parsed_again = self.lazy.lazy_compiled.len();
        let id = self.compile_class_method(
            method,
            Some(context.element_span),
            &context.scopes,
            context.parent,
            None,
            None,
            false,
            context.home_atom,
            context.with_depth,
        );
        context.scopes = context.scopes.into_memo();
        // A first-call stub of a released body is not recorded (as `compile_plain_function`
        // records none): a record of the whole method would recompile the body on its first
        // read, with the constants and captures the load never laid out for it. A method
        // parsed again at the load (`lazy_compiled`) keeps its record.
        let stub = released && self.lazy.lazy_compiled.len() == parsed_again;
        // A decorator's expression is part of the class element's text and belongs to the
        // code around the class, so the method alone does not parse from it.
        if method.decorators.is_empty() && !stub {
            self.record_replay_call(
                id,
                entry,
                private_names,
                replay::ReplayCall::ClassMethod(context),
            );
        }
        id
    }

    /// An arrow function, compiled from its syntax and `context`.
    pub(super) fn compile_replayable_arrow(
        &mut self,
        arrow: &oxc_ast::ast::ArrowFunctionExpression<'_>,
        mut context: replay::ArrowContext,
    ) -> u32 {
        self.take_outer(arrow.span.start, |scopes, strict| {
            (context.scopes, context.inherited_strict, context.with_depth) = (scopes, strict, 0)
        });
        if self.replays.replayable_source {
            context.scopes = context.scopes.recording();
        }
        let entry = self.cursors();
        let private_names = (self.private_name_references, self.private_name_ids.len());
        // A released body is not recorded, as `compile_plain_function` does not: its replay
        // would compile the arrow whole, with the captures and constants the load never laid out.
        let released = lazy_bodies::is_released_arrow(arrow);
        let id = if released {
            self.compile_released_arrow(arrow, &context)
        } else {
            self.compile_arrow_function(arrow, &context)
        };
        context.scopes = context.scopes.into_memo();
        if !released {
            self.record_replay_call(id, entry, private_names, replay::ReplayCall::Arrow(context));
        }
        id
    }

    /// Locate a delimiter between OXC-owned expression boundaries. Comment text
    /// is excluded using OXC's own spans, including comments containing delimiters.
    pub(super) fn source_delimiter(&self, start: u32, end: u32, delimiter: char) -> u32 {
        source_syntax::delimiter(
            self.text,
            &self.script.source_comments,
            start,
            end,
            delimiter,
        )
    }

    /// The source offset a position records: a byte of the text, clamped to its end. Its line
    /// and column are derived from it only when something asks (`ProgramSource::position`).
    pub(super) fn source_offset(&self, offset: u32) -> u32 {
        offset.min(u32::try_from(self.text.len()).unwrap_or(u32::MAX))
    }

    /// Emits every function of `program`: all the compiler reads of its tree. `finish` makes
    /// the residual program from what this leaves, after the caller has dropped the tree.
    /// The names a script's or module's top-level declarations bind: the lexical ones, and of
    /// those the immutable ones.
    pub(super) fn global_declaration_names(body: &[Statement<'_>]) -> (Vec<String>, Vec<String>) {
        let mut global_lexical_names = Vec::new();
        let mut global_immutable_names = Vec::new();
        for statement in body {
            Self::collect_global_statement_names(
                statement,
                &mut global_lexical_names,
                &mut global_immutable_names,
            );
        }
        (global_lexical_names, global_immutable_names)
    }

    pub(super) fn collect_global_statement_names(
        statement: &Statement<'_>,
        lexical: &mut Vec<String>,
        immutable: &mut Vec<String>,
    ) {
        match statement {
            Statement::VariableDeclaration(declaration)
                if is_lexical_binding_declaration(declaration.kind) =>
            {
                Self::collect_variable_names(declaration, lexical, immutable);
            }
            Statement::ClassDeclaration(declaration) => {
                if let Some(identifier) = &declaration.id {
                    lexical.push(identifier.name.to_string());
                }
            }
            Statement::ImportDeclaration(import) if import.phase.is_none() => {
                for binding in module_import_bindings(std::slice::from_ref(statement)) {
                    lexical.push(binding.local.clone());
                    immutable.push(binding.local);
                }
            }
            Statement::ExportDeclaration(export) => {
                Self::collect_export_names(&export.declaration, lexical, immutable)
            }
            Statement::ExportDefaultDeclaration(export) => {
                if let oxc_ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(class) =
                    &export.declaration
                    && let Some(identifier) = &class.id
                {
                    lexical.push(identifier.name.to_string());
                }
            }
            _ => {}
        }
    }

    pub(super) fn collect_export_names(
        declaration: &Declaration<'_>,
        lexical: &mut Vec<String>,
        immutable: &mut Vec<String>,
    ) {
        match declaration {
            Declaration::VariableDeclaration(declaration)
                if is_lexical_binding_declaration(declaration.kind) =>
            {
                Self::collect_variable_names(declaration, lexical, immutable);
            }
            Declaration::ClassDeclaration(declaration) => {
                if let Some(identifier) = &declaration.id {
                    lexical.push(identifier.name.to_string());
                }
            }
            _ => {}
        }
    }

    pub(super) fn collect_variable_names(
        declaration: &VariableDeclaration<'_>,
        lexical: &mut Vec<String>,
        immutable: &mut Vec<String>,
    ) {
        for declarator in &declaration.declarations {
            early::collect_pattern_names(&declarator.id, lexical);
            if is_immutable_binding_declaration(declaration.kind) {
                early::collect_pattern_names(&declarator.id, immutable);
            }
        }
    }
}
