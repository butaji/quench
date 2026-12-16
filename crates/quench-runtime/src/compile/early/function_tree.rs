use super::*;

/// What one walk of a program finds of its functions: their number, which sizes the
/// compiler's function table, and the first restricted assignment and the last parameter
/// error that `StrictRestrictedAssignmentEarlyError` and `ParameterEarlyErrors` report. Their
/// strictness differs (a class method is strict for the first, not the second), so each keeps
/// its own.
pub(in crate::compile) struct FunctionTreeFacts {
    pub(in crate::compile) functions: usize,
    pub(in crate::compile) restricted_assignment: Option<&'static str>,
    pub(in crate::compile) parameter_error: Option<String>,
}

/// The source functions of `program` and the early errors Quench's own checks find in it,
/// in the order a compilation reports them.
pub(in crate::compile) fn program_early_errors(
    program: &Program<'_>,
    strict: bool,
) -> (usize, Vec<String>) {
    let facts = function_tree_facts(program, strict);
    let errors = facts
        .restricted_assignment
        .map(|name| format!("SyntaxError: assignment to {name} is not allowed in strict mode"))
        .into_iter()
        .chain(
            strict
                .then(|| strict_octal_numeric_early_error(program))
                .flatten(),
        )
        .chain(block_early_error(program, strict))
        .chain(strict_binding_early_error(program, strict))
        .chain(facts.parameter_error)
        .collect();
    (facts.functions, errors)
}

pub(in crate::compile) fn function_tree_facts(
    program: &Program<'_>,
    strict: bool,
) -> FunctionTreeFacts {
    let mut walk = FunctionTreeWalk {
        functions: 0,
        restricted: StrictRestrictedAssignmentEarlyError {
            strict,
            found: None,
        },
        parameters: ParameterEarlyErrors {
            strict,
            in_parameters: false,
            async_parameters: false,
            yield_parameters_forbidden: false,
            error: None,
        },
    };
    ast_visit::visit_program(&mut walk, program);
    FunctionTreeFacts {
        functions: walk.functions,
        restricted_assignment: walk.restricted.found,
        parameter_error: walk.parameters.error,
    }
}

pub(super) struct FunctionTreeWalk {
    pub(super) functions: usize,
    pub(super) restricted: StrictRestrictedAssignmentEarlyError,
    pub(super) parameters: ParameterEarlyErrors,
}

/// What each check keeps of its enclosing function, restored when the walk leaves one.
#[derive(Clone, Copy)]
pub(super) struct EnclosingFunction {
    pub(super) restricted_strict: bool,
    pub(super) strict: bool,
    pub(super) in_parameters: bool,
    pub(super) async_parameters: bool,
    pub(super) yield_parameters_forbidden: bool,
}

impl FunctionTreeWalk {
    pub(super) fn enclosing(&self) -> EnclosingFunction {
        EnclosingFunction {
            restricted_strict: self.restricted.strict,
            strict: self.parameters.strict,
            in_parameters: self.parameters.in_parameters,
            async_parameters: self.parameters.async_parameters,
            yield_parameters_forbidden: self.parameters.yield_parameters_forbidden,
        }
    }

    pub(super) fn restore(&mut self, enclosing: EnclosingFunction) {
        self.restricted.strict = enclosing.restricted_strict;
        self.parameters.strict = enclosing.strict;
        self.parameters.in_parameters = enclosing.in_parameters;
        self.parameters.async_parameters = enclosing.async_parameters;
        self.parameters.yield_parameters_forbidden = enclosing.yield_parameters_forbidden;
    }
}

pub(super) fn has_use_strict(directives: &[oxc_ast::ast::Directive<'_>]) -> bool {
    directives
        .iter()
        .any(|directive| directive.directive == "use strict")
}

impl<'a> AstVisitor<'a> for FunctionTreeWalk {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[
            AstKind::Function,
            AstKind::ArrowFunctionExpression,
            AstKind::FormalParameters,
            AstKind::IdentifierReference,
            AstKind::AssignmentExpression,
            AstKind::UpdateExpression,
            AstKind::UnaryExpression,
        ])
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) -> WalkControl {
        self.functions += 1;
        let own_strict = function
            .body
            .as_ref()
            .is_some_and(|body| has_use_strict(&body.directives));
        self.parameters
            .validate_function(&function.params, own_strict);
        if let Some(body) = &function.body {
            self.parameters
                .validate_parameter_body(&function.params, &body.statements);
        }
        let enclosing = self.enclosing();
        self.restricted.strict |= own_strict || flags.is_strict_mode();
        self.parameters.strict |= own_strict;
        self.parameters.in_parameters = false;
        self.parameters.async_parameters = function.r#async;
        self.parameters.yield_parameters_forbidden = function.generator;
        ast_visit::walk_function(self, function, flags);
        self.restore(enclosing);
        WalkControl::Skip
    }

    fn visit_arrow_function_expression(
        &mut self,
        function: &ArrowFunctionExpression<'a>,
    ) -> WalkControl {
        self.functions += 1;
        let own_strict = match &function.body {
            oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) => has_use_strict(&body.directives),
            _ => false,
        };
        self.parameters
            .validate_function(&function.params, own_strict);
        if let oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) = &function.body {
            self.parameters
                .validate_parameter_body(&function.params, &body.statements);
        }
        let enclosing = self.enclosing();
        self.restricted.strict |= own_strict;
        self.parameters.strict |= own_strict;
        self.parameters.in_parameters = false;
        self.parameters.async_parameters = function.r#async;
        self.parameters.yield_parameters_forbidden = false;
        ast_visit::walk_arrow_function_expression(self, function);
        self.restore(enclosing);
        WalkControl::Skip
    }

    fn visit_formal_parameters(&mut self, params: &FormalParameters<'a>) -> WalkControl {
        let previous = self.parameters.in_parameters;
        self.parameters.in_parameters = true;
        ast_visit::walk_formal_parameters(self, params);
        self.parameters.in_parameters = previous;
        WalkControl::Skip
    }

    fn visit_identifier_reference(
        &mut self,
        identifier: &oxc_ast::ast::IdentifierReference<'a>,
    ) -> WalkControl {
        let parameters = &mut self.parameters;
        let name = identifier.name.as_str();
        if name == "yield"
            && (parameters.strict
                || parameters.in_parameters && parameters.yield_parameters_forbidden)
        {
            parameters.error = Some("SyntaxError: yield identifier is not allowed here".into());
        } else if name == "await" && parameters.in_parameters && parameters.async_parameters {
            parameters.error =
                Some("SyntaxError: await identifier is not allowed in async parameters".into());
        }
        WalkControl::Continue
    }

    fn visit_assignment_expression(&mut self, expression: &AssignmentExpression<'a>) -> WalkControl {
        if self.restricted.strict
            && let Some(name) = expression
                .left
                .as_simple_assignment_target()
                .and_then(StrictRestrictedAssignmentEarlyError::restricted_target)
        {
            self.restricted.found.get_or_insert(name);
        }
        WalkControl::Continue
    }

    fn visit_update_expression(&mut self, expression: &UpdateExpression<'a>) -> WalkControl {
        if self.restricted.strict
            && let Some(name) =
                StrictRestrictedAssignmentEarlyError::restricted_target(&expression.argument)
        {
            self.restricted.found.get_or_insert(name);
        }
        WalkControl::Continue
    }

    fn visit_unary_expression(&mut self, expression: &UnaryExpression<'a>) -> WalkControl {
        if self.restricted.strict
            && expression.operator == oxc_syntax::operator::UnaryOperator::Delete
            && let Expression::Identifier(identifier) = &expression.argument
            && let Some(name) =
                StrictRestrictedAssignmentEarlyError::restricted_name(identifier.name.as_str())
        {
            self.restricted.found.get_or_insert(name);
        }
        WalkControl::Continue
    }
}
