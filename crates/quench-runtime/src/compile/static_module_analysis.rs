use super::*;

impl Engine {
    /// V8 excludes tagged templates from eval's compilation cache because each
    /// evaluation owns distinct template objects, including nested function sites.
    pub(crate) fn eval_has_tagged_template(source: &str) -> bool {
        source_routes::routes().map_or(false, |routes| (routes.eval_has_tagged_template)(source))
    }

    pub(crate) fn eval_has_tagged_template_source(source: &str) -> bool {
        use oxc_ast_visit::Visit;
        struct TaggedTemplate(bool);
        impl<'a> Visit<'a> for TaggedTemplate {
            fn visit_tagged_template_expression(&mut self, _: &TaggedTemplateExpression<'a>) {
                self.0 = true;
            }
        }
        let allocator = Allocator::with_capacity(source.len());
        let parsed = Parser::new(&allocator, source, SourceType::script()).parse();
        if stack::validate_parsed(&parsed).is_err() || !parsed.diagnostics.is_empty() {
            return true;
        }
        let mut visitor = TaggedTemplate(false);
        visitor.visit_program(&parsed.program);
        visitor.0
    }

    pub(crate) fn eval_single_regexp_literal(source: &str) -> Option<EvalRegExpLiteral> {
        source_routes::routes().map_or(None, |routes| (routes.eval_single_regexp_literal)(source))
    }

    pub(crate) fn eval_single_regexp_literal_source(source: &str) -> Option<EvalRegExpLiteral> {
        if !may_begin_single_regexp_literal(source) {
            return None;
        }
        let allocator = Allocator::with_capacity(source.len());
        let parsed = Parser::new(&allocator, source, SourceType::script()).parse();
        if stack::validate_parsed(&parsed).is_err() {
            return None;
        }
        if !parsed.diagnostics.is_empty() || parsed.program.body.len() != 1 {
            return None;
        }
        let Statement::ExpressionStatement(statement) = &parsed.program.body[0] else {
            return None;
        };
        let Expression::RegExpLiteral(literal) = statement.expression.without_parentheses() else {
            return None;
        };
        let flags = [
            ('d', RegExpFlags::D),
            ('g', RegExpFlags::G),
            ('i', RegExpFlags::I),
            ('m', RegExpFlags::M),
            ('s', RegExpFlags::S),
            ('u', RegExpFlags::U),
            ('v', RegExpFlags::V),
            ('y', RegExpFlags::Y),
        ]
        .into_iter()
        .filter_map(|(flag, bit)| literal.regex.flags.contains(bit).then_some(flag))
        .collect();
        Some(EvalRegExpLiteral {
            span: literal.span.start as usize..literal.span.end as usize,
            flags,
        })
    }

    pub(crate) fn class_eval_references_arguments(source: &str) -> bool {
        source_routes::routes().map_or(false, |routes| {
            (routes.class_eval_references_arguments)(source)
        })
    }

    pub(crate) fn class_eval_references_arguments_source(source: &str) -> bool {
        let context = eval_context_source(source, &[], true);
        let allocator = Allocator::with_capacity(context.len());
        let mut parsed = annex_b_targets::parse_program(&allocator, &context, SourceType::script());
        if stack::validate_parsed(&parsed).is_err() || !parsed.diagnostics.is_empty() {
            return false; // The normal eval compiler owns syntax and exhaustion errors.
        }
        eval_method_body(&mut parsed.program, false)
            .is_some_and(|body| early::class_eval_references_arguments(&body.statements))
    }

    /// The SyntaxError message of a module source's first early error, if it has one.
    /// A static module's link plan, when its text has no early error and the stack bounds
    /// its syntax (`static_module_analysis`).
    pub(crate) fn static_module_plan(source: &str, module_name: &str) -> Option<StaticModulePlan> {
        Self::static_module_analysis(source, module_name)
            .plan
            .clone()
    }

    /// What a static module's text says before it links, from one parse and semantic check,
    /// memoized for the thread by the text and name: linking and evaluating a module asks for
    /// it several times (a module graph parsed each module three times, 12% of a Babel run).
    pub(crate) fn static_module_analysis(
        source: &str,
        module_name: &str,
    ) -> Rc<StaticModuleAnalysis> {
        Self::static_module_analysis_with(source, module_name, false, |analyze| analyze())
    }

    /// Whether `text`, a compiled module's kept text, is `source` as the compiler reads it: as
    /// given, or with its hashbang blanked (`early::normalize_hashbang`).
    pub(crate) fn compiled_module_text_is(text: &str, source: &str) -> bool {
        text == source || text == &*early::normalize_hashbang(source)
    }

    /// `static_module_analysis`, whose memo misses `obtain`, which analyzes the text with the
    /// function it is given or finds the analysis elsewhere (a host's compile cache).
    pub(crate) fn static_module_analysis_with(
        source: &str,
        module_name: &str,
        typescript: bool,
        obtain: impl FnOnce(&dyn Fn() -> StaticModuleAnalysis) -> StaticModuleAnalysis,
    ) -> Rc<StaticModuleAnalysis> {
        thread_local! {
            static ANALYSES: std::cell::RefCell<FxHashMap<StaticModuleTextKey, Rc<StaticModuleAnalysis>>> =
                std::cell::RefCell::default();
        }
        let key = StaticModuleTextKey::of(source, module_name, typescript);
        if let Some(analysis) = ANALYSES.with(|analyses| analyses.borrow().get(&key).cloned()) {
            return analysis;
        }
        let analysis = Rc::new(obtain(&|| {
            Self::analyze_static_module(source, module_name, typescript)
        }));
        ANALYSES.with(|analyses| analyses.borrow_mut().insert(key, analysis.clone()));
        analysis
    }

    fn analyze_static_module(
        source: &str,
        module_name: &str,
        typescript: bool,
    ) -> StaticModuleAnalysis {
        source_routes::routes().map_or(
            StaticModuleAnalysis {
                early_error: None,
                plan: None,
            },
            |routes| (routes.analyze_static_module)(source, module_name, typescript),
        )
    }

    pub(crate) fn analyze_static_module_source(
        source: &str,
        module_name: &str,
        typescript: bool,
    ) -> StaticModuleAnalysis {
        let unbounded = StaticModuleAnalysis {
            early_error: None,
            plan: None,
        };
        // No source-derived proof is available in execution-only support.
        // Archived analysis may still satisfy static_module_analysis_with;
        // otherwise execution must use linked code or fail its admission guard.
        if !crate::DYNAMIC_EXECUTION_ENABLED {
            return unbounded;
        }
        let normalized = early::normalize_hashbang(source);
        let allocator = Allocator::with_capacity(
            normalized
                .len()
                .saturating_mul(MODULE_ARENA_BYTES_PER_SOURCE_BYTE),
        );
        let (mut parsed, type_only_imports) =
            match checked_module_parse(&allocator, &normalized, typescript) {
                Ok(checked) => checked,
                Err(analysis) => return analysis,
            };
        Self::admit_typescript(&allocator, &mut parsed.program);
        typescript::elide_type_only_imports(
            &mut parsed.program,
            &type_only_imports,
            &mut crate::bytecode::DeclaredTypes::default(),
        );
        StaticModuleAnalysis {
            early_error: None,
            plan: Some(StaticModulePlan {
                link_plan: Self::module_link_plan(&parsed.program.body, module_name),
                requests: module_requests(&parsed.program.body),
                has_top_level_await: has_top_level_await(&parsed.program.body),
            }),
        }
    }

    /// Admit a typed tree (`typescript::admit`): its declared environment kept apart from
    /// code generation, its run-time forms (enums, namespaces, parameter properties) in
    /// place. Every compile parse admits through `lazy_bodies::parse`; a host that reads
    /// module structure from its own parse admits here.
    pub fn admit_typescript<'a>(allocator: &'a Allocator, program: &mut Program<'a>) {
        if program.source_type.is_typescript() {
            typescript::admit(
                allocator,
                program,
                &mut crate::bytecode::DeclaredTypes::default(),
            );
        }
    }

    /// Whether typed text keeps module syntax once admitted (type-only imports and exports
    /// are declarations, not module syntax): a `.ts` file's goal when no package scope
    /// declares one. None when it does not parse.
    pub fn typescript_has_module_syntax(source: &str) -> Option<bool> {
        source_routes::routes().map_or(None, |routes| (routes.typescript_has_module_syntax)(source))
    }

    pub(crate) fn typescript_has_module_syntax_source(source: &str) -> Option<bool> {
        if !crate::DYNAMIC_EXECUTION_ENABLED {
            return None;
        }
        let allocator = Allocator::with_capacity(
            source
                .len()
                .saturating_mul(TYPESCRIPT_ARENA_BYTES_PER_SOURCE_BYTE),
        );
        let mut parsed = Parser::new(
            &allocator,
            source,
            SourceType::unambiguous().with_typescript(true),
        )
        .with_options(oxc_parser::ParseOptions {
            allow_return_outside_function: true,
            ..Default::default()
        })
        .parse();
        if !parsed.diagnostics.is_empty() || stack::validate_parsed(&parsed).is_err() {
            return None;
        }
        Self::admit_typescript(&allocator, &mut parsed.program);
        Some(
            parsed
                .program
                .body
                .iter()
                .any(Statement::is_module_declaration),
        )
    }

    /// The functions of TypeScript `source` a checker can give parameter types for, as UTF-8
    /// offsets into `source`; `None` when it does not parse.
    pub fn typescript_parameter_sites(source: &str) -> Option<Vec<typescript::ParameterSite>> {
        source_routes::routes().map_or(None, |routes| (routes.typescript_parameter_sites)(source))
    }

    pub(crate) fn typescript_parameter_sites_source(
        source: &str,
    ) -> Option<Vec<typescript::ParameterSite>> {
        // Without the front end no source is parsed (a static image's support).
        if !cfg!(feature = "source") {
            return None;
        }
        let allocator = Allocator::with_capacity(
            source
                .len()
                .saturating_mul(TYPESCRIPT_ARENA_BYTES_PER_SOURCE_BYTE),
        );
        let parsed = Parser::new(
            &allocator,
            source,
            SourceType::unambiguous().with_typescript(true),
        )
        .with_options(oxc_parser::ParseOptions {
            allow_return_outside_function: true,
            ..Default::default()
        })
        .parse();
        parsed
            .diagnostics
            .is_empty()
            .then(|| typescript::parameter_sites(&parsed.program))
    }

    /// Install a checker's parameter types for `text`, the exact source a later compile
    /// receives; they narrow its declared parameter facts (`typescript::checked`).
    pub fn register_checked_typescript_parameters(
        text: &str,
        checked: typescript::CheckedParameters,
    ) {
        typescript::register_checked_parameters(text, checked);
    }

    /// Runtime requests of an admitted tree (type-only module syntax is declarations).
    pub fn module_requests(program: &Program<'_>) -> Vec<ModuleRequest> {
        module_requests(&program.body)
    }

    pub(super) fn module_link_plan(
        statements: &[Statement<'_>],
        module_name: &str,
    ) -> Option<ModuleLinkPlan> {
        let mut plan = ModuleLinkPlan {
            locals: Vec::new(),
            reexports: Vec::new(),
            hoisted_functions: module_hoisted_functions(statements, module_name),
        };
        for statement in statements {
            append_module_link_statement(statement, module_name, &mut plan)?;
        }
        let imports = module_import_bindings(statements)
            .into_iter()
            .map(|binding| (binding.local.clone(), binding))
            .collect::<FxHashMap<_, _>>();
        plan.locals = Self::split_import_locals(plan.locals, &imports, &mut plan.reexports)?;
        Some(plan)
    }

    /// The locals that name an import are re-exported from the import's source; the rest stay locals.
    fn split_import_locals(
        locals: Vec<(String, String)>,
        imports: &FxHashMap<String, ModuleImportBinding>,
        reexports: &mut Vec<StaticModuleReexport>,
    ) -> Option<Vec<(String, String)>> {
        let mut kept = Vec::with_capacity(locals.len());
        for (local, exported) in locals {
            let Some(import) = imports.get(&local) else {
                kept.push((local, exported));
                continue;
            };
            if matches!(
                import.phase,
                ModuleRequestPhase::Source | ModuleRequestPhase::Defer
            ) || import.module_type.is_some()
            {
                kept.push((local, exported));
                continue;
            }
            if import.phase != ModuleRequestPhase::Evaluation {
                return None;
            }
            reexports.push(match &import.imported {
                ModuleImportName::Namespace => StaticModuleReexport::Namespace {
                    source: import.source.clone(),
                    exported,
                },
                ModuleImportName::Named(imported) => StaticModuleReexport::Named {
                    source: import.source.clone(),
                    imported: imported.clone(),
                    exported,
                },
            });
        }
        Some(kept)
    }

    /// `read` of the program of a static module's text, parsed and checked as a module, or None
    /// where it does not parse or check. One parse serves every reading of the text
    /// (`static_module_outcome`).
    fn with_static_module<R>(
        source: &str,
        read: impl FnOnce(&Program<'_>) -> Option<R>,
    ) -> Option<R> {
        if !crate::DYNAMIC_EXECUTION_ENABLED {
            return None;
        }
        let normalized = early::normalize_hashbang(source);
        let allocator = Allocator::with_capacity(
            normalized
                .len()
                .saturating_mul(MODULE_ARENA_BYTES_PER_SOURCE_BYTE),
        );
        let parsed = Parser::new(&allocator, &normalized, SourceType::mjs()).parse();
        if stack::validate_parsed(&parsed).is_err() {
            return None;
        }
        if !parsed.diagnostics.is_empty() {
            return None;
        }
        let semantic = oxc_semantic::SemanticBuilder::new()
            .with_check_syntax_error(true)
            .build(&parsed.program);
        if !semantic.diagnostics.is_empty() {
            return None;
        }
        read(&parsed.program)
    }

    /// What a static module's text evaluates to without running it: its exports, else the value
    /// its program throws.
    pub(crate) fn static_module_outcome(
        source: &str,
        module_name: &str,
    ) -> Option<StaticModuleOutcome> {
        source_routes::routes().map_or(None, |routes| {
            (routes.static_module_outcome)(source, module_name)
        })
    }

    pub(crate) fn static_module_outcome_source(
        source: &str,
        module_name: &str,
    ) -> Option<StaticModuleOutcome> {
        Self::with_static_module(source, |program| {
            Self::static_module_exports_of(program, module_name)
                .map(StaticModuleOutcome::Exports)
                .or_else(|| Self::static_module_throw_of(program).map(StaticModuleOutcome::Throw))
        })
    }

    /// The thrown error of `throw new Error(...)` and its standard siblings, when the name and message are static.
    fn static_error_throw(
        expression: &oxc_ast::ast::NewExpression<'_>,
    ) -> Option<StaticModuleThrow> {
        let Expression::Identifier(identifier) = &expression.callee else {
            return None;
        };
        let name = match identifier.name.as_str() {
            "Error" | "EvalError" | "RangeError" | "ReferenceError" | "SyntaxError"
            | "TypeError" | "URIError" => identifier.name.to_string(),
            _ => return None,
        };
        let message = match expression.arguments.as_slice() {
            [] => None,
            [oxc_ast::ast::Argument::SpreadElement(_)] => return None,
            [argument] => Some(binding_time::expression(argument.as_expression()?)?),
            _ => return None,
        };
        Some(StaticModuleThrow::Error { name, message })
    }

    /// The value a static module's program throws, when its only statement besides empty ones is
    /// a throw (`static_module_outcome`).
    fn static_module_throw_of(program: &Program<'_>) -> Option<StaticModuleThrow> {
        let mut thrown = None;
        for statement in &program.body {
            match statement {
                Statement::EmptyStatement(_) => {}
                Statement::ThrowStatement(statement) if thrown.is_none() => {
                    let value = match &statement.argument {
                        Expression::NewExpression(expression) => {
                            Self::static_error_throw(expression)?
                        }
                        expression => {
                            StaticModuleThrow::Value(binding_time::expression(expression)?)
                        }
                    };
                    thrown = Some(value);
                }
                _ => return None,
            }
        }
        thrown
    }

    pub(crate) fn static_module_exports(
        source: &str,
        module_name: &str,
    ) -> Option<Vec<(String, Constant)>> {
        source_routes::routes()
            .and_then(|routes| (routes.static_module_exports)(source, module_name))
    }

    pub(crate) fn static_module_exports_source(
        source: &str,
        module_name: &str,
    ) -> Option<Vec<(String, Constant)>> {
        Self::with_static_module(source, |program| {
            Self::static_module_exports_of(program, module_name)
        })
    }

    /// The exports of a static module's program, when it only declares them
    /// (`static_module_outcome`).
    fn static_module_exports_of(
        program: &Program<'_>,
        module_name: &str,
    ) -> Option<Vec<(String, Constant)>> {
        let mut bindings = FxHashMap::default();
        let mut exports = Vec::new();
        for statement in &program.body {
            Self::static_module_export_statement(
                statement,
                module_name,
                &mut bindings,
                &mut exports,
            )?;
        }
        let mut resolved = Vec::with_capacity(exports.len());
        for (local, exported) in exports {
            resolved.push((exported, bindings.get(&local)?.clone()));
        }
        resolved.sort_by(|left, right| left.0.encode_utf16().cmp(right.0.encode_utf16()));
        Some(resolved)
    }

    /// Records the default export of a static module, whose value is `expression` as its bindings give it.
    fn static_module_default_export(
        expression: &Expression<'_>,
        bindings: &mut FxHashMap<String, Constant>,
        exports: &mut Vec<(String, String)>,
    ) -> Option<()> {
        let value = match expression {
            Expression::Identifier(identifier) => bindings.get(identifier.name.as_str())?.clone(),
            expression => binding_time::expression(expression)?,
        };
        exports.push(("\0quench:module-default".into(), "default".into()));
        bindings.insert("\0quench:module-default".into(), value);
        Some(())
    }

    /// Records the bindings and the exports (local name, exported name) of one top-level statement.
    fn static_module_export_statement(
        statement: &Statement<'_>,
        module_name: &str,
        bindings: &mut FxHashMap<String, Constant>,
        exports: &mut Vec<(String, String)>,
    ) -> Option<()> {
        match statement {
            Statement::EmptyStatement(_) => {}
            Statement::VariableDeclaration(declaration) => {
                static_module_bindings(declaration, bindings)?;
            }
            Statement::ExportDeclaration(export) => {
                let Declaration::VariableDeclaration(declaration) = &export.declaration else {
                    return None;
                };
                let names = static_module_bindings(declaration, bindings)?;
                exports.extend(names.into_iter().map(|name| (name.clone(), name)));
            }
            Statement::ExportNamedDeclaration(export) => {
                push_specifier_exports(&export.specifiers, exports)
            }
            Statement::ExportFromDeclaration(export)
                if same_module_path(module_name, export.source.value.as_str()) =>
            {
                push_specifier_exports(&export.specifiers, exports);
            }
            Statement::ExportDefaultDeclaration(export) => {
                let expression = export.declaration.as_expression()?;
                Self::static_module_default_export(expression, bindings, exports)?;
            }
            _ => return None,
        }
        Some(())
    }

    pub(crate) fn module_export_names(
        source: &str,
        module_name: &str,
    ) -> Option<Vec<(String, String)>> {
        let plan = Self::static_module_plan(source, module_name)?;
        let link_plan = plan.link_plan?;
        link_plan.reexports.is_empty().then_some(link_plan.locals)
    }

    /// Whether `source` parses as `source_type` with no syntax error OXC reports, holding
    /// one function's tree at a time (`lazy_bodies::syntax_valid`).
    pub fn syntax_valid(source: &str, source_type: SourceType) -> bool {
        lazy_bodies::syntax_valid(source, source_type)
    }

    /// Parse TypeScript directly: annotations remain available to analysis and
    /// replay. They do not establish runtime representation invariants.
    pub fn specialize_typescript(
        source: &str,
        name: &str,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        source_routes::enable();
        Self::specialize_with_mode(
            source,
            name,
            SpecializationMode::Enabled,
            &NoAtomPrefix,
            SourceType::script().with_typescript(true),
            false,
            false,
            false,
        )
    }
}

/// The exports of an export list: each specifier's local and exported names.
fn push_specifier_exports(specifiers: &[ExportSpecifier<'_>], exports: &mut Vec<(String, String)>) {
    for specifier in specifiers {
        exports.push((
            module_export_name(&specifier.local),
            module_export_name(&specifier.exported),
        ));
    }
}

/// The module's parse, checked as its analysis needs: an `Err` analysis when the tree exhausts
/// the stack or the parse or semantic check reports an error, else the parse with the spans of
/// its type-only imports.
fn checked_module_parse<'a>(
    allocator: &'a Allocator,
    normalized: &'a str,
    typescript: bool,
) -> Result<(oxc_parser::ParserReturn<'a>, Vec<Span>), StaticModuleAnalysis> {
    let parsed = Parser::new(
        allocator,
        normalized,
        SourceType::mjs().with_typescript(typescript),
    )
    .parse();
    if stack::validate_parsed(&parsed).is_err() {
        return Err(StaticModuleAnalysis {
            early_error: None,
            plan: None,
        });
    }
    if let Some(error) = parsed.diagnostics.first() {
        return Err(StaticModuleAnalysis {
            early_error: Some(syntax_message::parse_failure(normalized, error)),
            plan: None,
        });
    }
    let semantic = oxc_semantic::SemanticBuilder::new()
        .with_check_syntax_error(true)
        .build(&parsed.program);
    if let Some(error) = semantic.diagnostics.first() {
        return Err(StaticModuleAnalysis {
            early_error: Some(error.message.to_string()),
            plan: None,
        });
    }
    let type_only_imports =
        typescript::type_only_imports(&parsed.program, semantic.semantic.scoping());
    drop(semantic);
    Ok((parsed, type_only_imports))
}
