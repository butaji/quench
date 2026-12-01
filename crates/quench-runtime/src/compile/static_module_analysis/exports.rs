use super::*;

impl Engine {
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
    pub(super) fn static_error_throw(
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
    pub(super) fn static_module_throw_of(program: &Program<'_>) -> Option<StaticModuleThrow> {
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
    pub(super) fn static_module_exports_of(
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
    pub(super) fn static_module_default_export(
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
    pub(super) fn static_module_export_statement(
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
}
