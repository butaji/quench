use super::*;

pub(in crate::compile) fn is_direct_eval_call(call: &CallExpression<'_>) -> bool {
    !call.optional
        && matches!(call.callee.without_parentheses(), Expression::Identifier(id) if id.name == "eval")
}

pub(super) struct DirectEvalFinder {
    pub(super) facts: DirectEvalFacts,
    /// Whether the walk is in the body or expression body rather than the parameters.
    pub(super) in_body: bool,
}

impl DirectEvalFinder {
    pub(super) fn mark_dynamic(&mut self) {
        self.facts.binds_in_body |= self.in_body;
    }
}

impl<'a> AstVisitor<'a> for DirectEvalFinder {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[
            AstKind::CallExpression,
            AstKind::WithStatement,
            AstKind::UnaryExpression,
        ])
        .with_skip(AstMask::FUNCTIONS_AND_ARROWS)
    }

    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) -> WalkControl {
        if is_direct_eval_call(call) {
            self.facts.eval = true;
            self.mark_dynamic();
            WalkControl::Skip
        } else {
            WalkControl::Continue
        }
    }

    fn visit_with_statement(&mut self, _: &oxc_ast::ast::WithStatement<'a>) -> WalkControl {
        self.mark_dynamic();
        WalkControl::Continue
    }

    fn visit_unary_expression(
        &mut self,
        expression: &oxc_ast::ast::UnaryExpression<'a>,
    ) -> WalkControl {
        if expression.operator == oxc_syntax::operator::UnaryOperator::Delete
            && matches!(
                expression.argument.without_parentheses(),
                Expression::Identifier(_)
            )
        {
            self.mark_dynamic();
        }
        WalkControl::Continue
    }
}

pub(super) struct ParameterEarlyErrors {
    pub(super) strict: bool,
    pub(super) in_parameters: bool,
    pub(super) async_parameters: bool,
    pub(super) yield_parameters_forbidden: bool,
    pub(super) error: Option<String>,
}

impl ParameterEarlyErrors {
    pub(super) fn validate_function(&mut self, params: &FormalParameters<'_>, own_strict: bool) {
        let strict = self.strict || own_strict;
        let simple = simple_parameter_list(params);
        let names = parameter_names(params);
        let duplicate = has_duplicate(&names);
        if duplicate
            && (strict
                || !simple
                || matches!(
                    params.kind,
                    FormalParameterKind::UniqueFormalParameters
                        | FormalParameterKind::ArrowFormalParameters
                ))
        {
            self.error = Some("SyntaxError: duplicate formal parameter".into());
            return;
        }
        if strict && names.iter().any(|name| strict_reserved(name)) {
            self.error = Some("SyntaxError: strict-reserved formal parameter".into());
            return;
        }
        if own_strict && !simple {
            self.error = Some(
                "SyntaxError: use strict directive is not allowed with non-simple parameters"
                    .into(),
            );
        }
    }

    pub(super) fn validate_parameter_body(
        &mut self,
        params: &FormalParameters<'_>,
        body: &[Statement<'_>],
    ) {
        let mut parameters = Vec::new();
        for item in &params.items {
            collect_pattern_names(&item.pattern, &mut parameters);
        }
        if let Some(rest) = &params.rest {
            collect_pattern_names(&rest.rest.argument, &mut parameters);
        }
        let parameters: FxHashSet<_> = parameters.into_iter().collect();
        let mut lexical = Vec::new();
        for statement in body {
            match statement {
                Statement::VariableDeclaration(declaration)
                    if declaration.kind != VariableDeclarationKind::Var =>
                {
                    for item in &declaration.declarations {
                        collect_pattern_names(&item.id, &mut lexical);
                    }
                }
                Statement::ClassDeclaration(class) => {
                    if let Some(name) = &class.id {
                        lexical.push(name.name.to_string());
                    }
                }
                _ => {}
            }
        }
        if lexical.iter().any(|name| parameters.contains(name)) {
            self.error = Some("SyntaxError: lexical declaration conflicts with parameter".into());
        }
    }
}

pub(super) fn validate_strict_expression(
    expression: &oxc_ast::ast::Expression<'_>,
    inherited_strict: bool,
) -> Option<String> {
    use oxc_ast::ast::Expression;
    match expression {
        Expression::FunctionExpression(function) => function.body.as_ref().and_then(|body| {
            let strict = inherited_strict
                || body
                    .directives
                    .iter()
                    .any(|directive| directive.directive == "use strict");
            validate_strict_statements(&body.statements, strict)
        }),
        Expression::ParenthesizedExpression(expression) => {
            validate_strict_expression(&expression.expression, inherited_strict)
        }
        Expression::CallExpression(call) => {
            if let Some(error) = validate_strict_expression(&call.callee, inherited_strict) {
                return Some(error);
            }
            for argument in &call.arguments {
                if let Some(expression) = argument.as_expression()
                    && let Some(error) = validate_strict_expression(expression, inherited_strict)
                {
                    return Some(error);
                }
            }
            None
        }
        _ => None,
    }
}

pub(super) fn strict_reserved(name: &str) -> bool {
    matches!(
        name,
        "implements"
            | "interface"
            | "let"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "static"
            | "yield"
            | "eval"
            | "arguments"
    )
}

/// Whether a parameter list has no rest, defaults or destructuring.
fn simple_parameter_list(params: &FormalParameters<'_>) -> bool {
    params.rest.is_none()
        && params.items.iter().all(|item| {
            item.initializer.is_none()
                && matches!(item.pattern, BindingPattern::BindingIdentifier(_))
        })
}

/// The names a parameter list binds, its rest parameter last.
fn parameter_names(params: &FormalParameters<'_>) -> Vec<String> {
    let mut names = Vec::new();
    for item in &params.items {
        collect_pattern_names(&item.pattern, &mut names);
    }
    if let Some(rest) = &params.rest {
        collect_pattern_names(&rest.rest.argument, &mut names);
    }
    names
}

fn has_duplicate(names: &[String]) -> bool {
    let mut seen = FxHashSet::default();
    names.iter().any(|name| !seen.insert(name.clone()))
}
