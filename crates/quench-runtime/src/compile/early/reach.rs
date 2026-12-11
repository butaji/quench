use super::*;

/// Whether a function with these parameters and body can observe a binding of `name` its
/// own scope would hold: a reference anywhere in them, or a direct eval, which can name it
/// at run time; nested functions included, which see the binding too.
pub(in crate::compile) fn function_may_reference(
    params: &FormalParameters<'_>,
    body: &[Statement<'_>],
    name: &str,
) -> bool {
    struct References<'n> {
        name: &'n str,
        found: bool,
    }
    impl<'a> Visit<'a> for References<'_> {
        fn visit_identifier_reference(
            &mut self,
            identifier: &oxc_ast::ast::IdentifierReference<'a>,
        ) {
            self.found |= identifier.name == self.name;
        }
        fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
            self.found |= is_direct_eval_call(call);
            walk::walk_call_expression(self, call);
        }
    }
    let mut references = References { name, found: false };
    references.visit_formal_parameters(params);
    for statement in body {
        references.visit_statement(statement);
    }
    references.found
}

pub(super) struct Reach<'n> {
    pub(super) bound: &'n [String],
    pub(super) reaches: bool,
}
impl<'a> Visit<'a> for Reach<'_> {
    fn visit_identifier_reference(&mut self, identifier: &oxc_ast::ast::IdentifierReference<'a>) {
        self.reaches |= identifier.name == "arguments"
            || self
                .bound
                .iter()
                .any(|name| identifier.name == name.as_str());
    }
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.reaches |= is_direct_eval_call(call);
        walk::walk_call_expression(self, call);
    }
    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {
        self.reaches = true;
    }
    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {
        self.reaches = true;
    }
    fn visit_class(&mut self, _: &oxc_ast::ast::Class<'a>) {
        self.reaches = true;
    }
}

/// Whether a parameter list's patterns and defaults evaluate without reaching its parameter
/// scope: no nested function or class, which would capture its bindings, no direct eval,
/// which could name them, no `arguments`, and no reference to a binding of the list itself,
/// whose dead zone a reference could reach (`bound` names them). Each argument's hidden slot
/// then holds a value only the list's own bindings read, as a register can.
pub(in crate::compile) fn parameters_reach_no_scope(
    params: &FormalParameters<'_>,
    bound: &[String],
) -> bool {
    let mut reach = Reach {
        bound,
        reaches: false,
    };
    reach.visit_formal_parameters(params);
    !reach.reaches
}

/// Whether evaluating `expression` makes a function or class, whose closure captures the
/// activation that runs it.
pub(in crate::compile) fn expression_makes_function(expression: &Expression<'_>) -> bool {
    struct Makes(bool);
    impl<'a> Visit<'a> for Makes {
        fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {
            self.0 = true;
        }
        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {
            self.0 = true;
        }
        fn visit_class(&mut self, _: &oxc_ast::ast::Class<'a>) {
            self.0 = true;
        }
    }
    let mut makes = Makes(false);
    makes.visit_expression(expression);
    makes.0
}

/// The direct-eval facts of one function's own code: its parameters (when it has a list), body
/// and expression body, not the functions nested in them.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::compile) struct DirectEvalFacts {
    /// A direct eval, which may name the function's bindings at run time.
    pub(in crate::compile) eval: bool,
    /// A direct eval, `with` statement or `delete` of a name in the body or expression body,
    /// which may give the functions nested in it binding sites to resolve through.
    pub(super) binds_in_body: bool,
}

impl DirectEvalFacts {
    /// Whether the function may bind names dynamically: a direct eval anywhere in its code, or
    /// a dynamic binding form in its body.
    pub(in crate::compile) fn binds_dynamically(self) -> bool {
        self.eval || self.binds_in_body
    }
}

/// Gathers `DirectEvalFacts` in one walk of a function's own code.
pub(in crate::compile) fn direct_eval_facts(
    params: Option<&FormalParameters<'_>>,
    body: &[Statement<'_>],
    expression: Option<&Expression<'_>>,
) -> DirectEvalFacts {
    let mut finder = DirectEvalFinder {
        facts: DirectEvalFacts::default(),
        in_body: false,
    };
    if let Some(params) = params {
        finder.visit_formal_parameters(params);
    }
    finder.in_body = true;
    for statement in body {
        finder.visit_statement(statement);
    }
    if let Some(expression) = expression {
        finder.visit_expression(expression);
    }
    finder.facts
}

/// How a body reaches its own `arguments` binding, ordered so the widest use found wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::compile) enum ArgumentsUse {
    None,
    /// Only `arguments.length` and `arguments[key]` reads: no call through, write to,
    /// `delete` of or escape of the object.
    Reads,
    /// Such reads, and the object itself as a value (`f(arguments)`): what receives it may
    /// write its elements, but no call through or write to it in the body.
    Passes,
    /// Any other reference.
    Escapes,
}

/// Whether `expression` names `arguments` itself.
pub(super) fn names_arguments(expression: &Expression<'_>) -> bool {
    matches!(expression.without_parentheses(), Expression::Identifier(identifier) if identifier.name == ARGUMENTS)
}
