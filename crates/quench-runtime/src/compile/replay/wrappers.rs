//! The source wrappers a replayed function is parsed inside: the text around its source that
//! gives it the syntactic context it had, and the span shift that moves a parse into the program.
use super::*;

/// The text around a function's source that gives it the syntactic context it had. A function
/// declaration parses again as one, and an expression as one: their names follow different
/// rules (`function* yield() {}` declares a generator only). A method's computed key belongs
/// to the code around it, which may be a generator or async function, so a method parses inside
/// an async generator, whose `yield` and `await` its own body does not see. An arrow keeps the
/// `this`, `super` and `new.target` of a constructor (strict code) or of a method (sloppy
/// code, which has no `super()` to keep).
/// `prefix` with the JSDoc comment that types the function at `start` from outside its text put
/// after it (`DeclaredTypes::leading_doc`), so the tree is the one the load annotated.
pub(in crate::compile) fn documented_prefix(
    program: &crate::bytecode::ResidualProgram,
    text: &str,
    start: u32,
    prefix: &str,
) -> String {
    let doc = program
        .declared_types
        .as_deref()
        .and_then(|declared| declared.leading_doc(start))
        .and_then(|(from, to)| text.get(from as usize..to as usize));
    match doc {
        Some(doc) => format!("{prefix}{doc} "),
        None => prefix.to_string(),
    }
}

pub(in crate::compile) fn replay_wrapper(
    call: &ReplayCall,
    strict: bool,
) -> (&'static str, &'static str) {
    match call {
        ReplayCall::Plain(context) => plain_function_wrapper(context),
        ReplayCall::ObjectMethod(_) => OBJECT_METHOD_WRAPPER,
        ReplayCall::ClassMethod(_) => CLASS_METHOD_WRAPPER,
        ReplayCall::Arrow(_) => arrow_wrapper(strict),
    }
}

/// The text around an object literal's method that parses it again, and around a class's.
pub(in crate::compile) const OBJECT_METHOD_WRAPPER: (&str, &str) =
    ("(async function*(){({", "})})");
pub(in crate::compile) const CLASS_METHOD_WRAPPER: (&str, &str) =
    ("(async function*(){(class{", "})})");

/// The method of an object literal `replay_wrapper` placed in an async generator.
pub(in crate::compile) fn wrapped_object_method<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::Function<'a>> {
    let Some(oxc_ast::ast::Expression::ObjectExpression(object)) = wrapped_method_holder(program)
    else {
        return None;
    };
    match object.properties.as_slice() {
        [oxc_ast::ast::ObjectPropertyKind::ObjectProperty(property)] => match &property.value {
            oxc_ast::ast::Expression::FunctionExpression(function) => Some(function),
            _ => None,
        },
        _ => None,
    }
}

/// The method of a class `replay_wrapper` placed in an async generator.
pub(in crate::compile) fn wrapped_class_method<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::MethodDefinition<'a>> {
    let Some(oxc_ast::ast::Expression::ClassExpression(class)) = wrapped_method_holder(program)
    else {
        return None;
    };
    match class.body.body.as_slice() {
        [oxc_ast::ast::ClassElement::MethodDefinition(method)] => Some(method),
        _ => None,
    }
}

/// The text around an arrow function's source that parses it again where it keeps the `this`,
/// `super` and `new.target` of the code around it.
pub(in crate::compile) fn arrow_wrapper(strict: bool) -> (&'static str, &'static str) {
    if strict {
        ("(class extends Object{constructor(){(", ")}})")
    } else {
        ("({m(){(", ")}})")
    }
}

/// The text around a function declaration's or expression's source that parses it again as
/// one (`replay_wrapper`).
pub(in crate::compile) fn plain_function_wrapper(
    context: &PlainFunctionContext,
) -> (&'static str, &'static str) {
    if context.expression {
        ("(", ")")
    } else if context.default_export {
        ("export default ", "")
    } else {
        ("", "")
    }
}

/// Moves every span of a tree parsed from wrapped text by `delta`, so the function's own
/// spans are offsets into the program's text again.
pub(in crate::compile) struct ShiftSpans(pub(in crate::compile) u32);

impl ShiftSpans {
    pub(in crate::compile) fn shift(&self, span: &mut oxc_span::Span) {
        span.start = span.start.wrapping_add(self.0);
        span.end = span.end.wrapping_add(self.0);
    }
}

impl<'a> crate::compile::ast_visit::mut_visit::AstMutVisitor<'a> for ShiftSpans {
    fn mask(&self) -> crate::compile::ast_visit::mut_visit::MutMask {
        crate::compile::ast_visit::mut_visit::MutMask::of(&[
            crate::compile::ast_visit::mut_visit::MutKind::Span,
        ])
    }

    fn visit_span(&mut self, span: &mut oxc_span::Span) -> crate::compile::ast_visit::WalkControl {
        self.shift(span);
        crate::compile::ast_visit::WalkControl::Continue
    }
}

pub(in crate::compile) fn parenthesized<'s, 'a>(
    expression: &'s oxc_ast::ast::Expression<'a>,
) -> Option<&'s oxc_ast::ast::Expression<'a>> {
    match expression {
        oxc_ast::ast::Expression::ParenthesizedExpression(inner) => Some(&inner.expression),
        _ => None,
    }
}

pub(in crate::compile) fn single_expression<'s, 'a>(
    statements: &'s [oxc_ast::ast::Statement<'a>],
) -> Option<&'s oxc_ast::ast::Expression<'a>> {
    match statements {
        [oxc_ast::ast::Statement::ExpressionStatement(statement)] => {
            parenthesized(&statement.expression)
        }
        _ => None,
    }
}

/// The arrow function a first-call chunk's text is, parenthesized.
pub(in crate::compile) fn wrapped_arrow_function<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::ArrowFunctionExpression<'a>> {
    match single_expression(program.body.as_slice())? {
        oxc_ast::ast::Expression::ArrowFunctionExpression(arrow) => Some(arrow),
        _ => None,
    }
}

/// The class or object `replay_wrapper` placed a method's source in, inside an async
/// generator.
pub(in crate::compile) fn wrapped_method_holder<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::Expression<'a>> {
    match single_expression(&program.body)? {
        oxc_ast::ast::Expression::FunctionExpression(holder) => {
            single_expression(&holder.body.as_ref()?.statements)
        }
        _ => None,
    }
}
