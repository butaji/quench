//! `CallPrinter`'s rendering of a call's callee expression, as V8 prints it in a non-callable TypeError
//! ("o.a.b", "(0 , f)", "[...]"): each expression kind renders its own text, and an unrendered one prints nothing.
use oxc_ast::ast::{
    ArrayExpression, ArrayExpressionElement, ChainElement, Expression, MemberExpression,
    SimpleAssignmentTarget, TemplateLiteral, UnaryExpression, UpdateExpression,
};

/// What `CallPrinter` prints for an operand it does not render.
const INTERMEDIATE_VALUE: &str = "(intermediate value)";

/// A nested call's arguments.
const CALL_ARGUMENTS: &str = "(...)";

/// The operands of a conditional expression, each printed as the intermediate value.
const CONDITIONAL_OPERANDS: usize = 3;

/// `CallPrinter::Find` once the call is found: `expression` printed, or the intermediate
/// value when it prints nothing or is not printed.
pub(super) fn find(expression: &Expression<'_>, print: bool) -> String {
    let printed = if print {
        render(expression)
    } else {
        String::new()
    };
    if printed.is_empty() {
        INTERMEDIATE_VALUE.to_owned()
    } else {
        printed
    }
}

/// `CallPrinter`'s rendering of `expression`; empty when it prints nothing.
fn render(expression: &Expression<'_>) -> String {
    let expression = expression.get_inner_expression();
    if let Some(member) = expression.as_member_expression() {
        return render_member(member);
    }
    render_name_or_call(expression)
        .or_else(|| render_operation(expression))
        .or_else(|| render_literal(expression))
        .unwrap_or_default()
}

/// Names, `this`, `super`, optional chains and calls.
fn render_name_or_call(expression: &Expression<'_>) -> Option<String> {
    Some(match expression {
        Expression::Identifier(identifier) => identifier.name.to_string(),
        Expression::ThisExpression(_) => "this".into(),
        Expression::Super(_) => "super".into(),
        Expression::ChainExpression(chain) => render_chain(&chain.expression),
        Expression::CallExpression(call) => {
            format!("{}{CALL_ARGUMENTS}", find(&call.callee, true))
        }
        // A nested construction's callee is not printed.
        Expression::NewExpression(_) => INTERMEDIATE_VALUE.into(),
        _ => return None,
    })
}

/// The element of an optional chain: a call, a non-null assertion or a member.
fn render_chain(element: &ChainElement<'_>) -> String {
    match element {
        ChainElement::CallExpression(call) => {
            format!("{}{CALL_ARGUMENTS}", find(&call.callee, true))
        }
        ChainElement::TSNonNullExpression(inner) => render(&inner.expression),
        element => element
            .as_member_expression()
            .map_or_else(String::new, render_member),
    }
}

/// Sequences, operators and assignments, printed with their operands.
fn render_operation(expression: &Expression<'_>) -> Option<String> {
    Some(match expression {
        Expression::SequenceExpression(sequence) => {
            let parts: Vec<String> = sequence
                .expressions
                .iter()
                .map(|part| find(part, true))
                .collect();
            format!("({})", parts.join(" , "))
        }
        Expression::BinaryExpression(binary) => {
            render_infix(&binary.left, binary.operator.as_str(), &binary.right)
        }
        Expression::LogicalExpression(logical) => {
            render_infix(&logical.left, logical.operator.as_str(), &logical.right)
        }
        Expression::UnaryExpression(unary) => render_unary(unary),
        Expression::UpdateExpression(update) => render_update(update),
        // Each operand is visited without printing (`CallPrinter::VisitConditional`).
        Expression::ConditionalExpression(_) => INTERMEDIATE_VALUE.repeat(CONDITIONAL_OPERANDS),
        // The target prints; the value is not visited for printing.
        Expression::AssignmentExpression(assignment) => assignment
            .left
            .as_simple_assignment_target()
            .map_or_else(String::new, render_simple_target),
        _ => return None,
    })
}

/// A binary or logical operation: `(left operator right)`.
fn render_infix(left: &Expression<'_>, operator: &str, right: &Expression<'_>) -> String {
    format!("({} {operator} {})", find(left, true), find(right, true))
}

/// A unary operation; a word operator (`typeof`) is followed by a space.
fn render_unary(unary: &UnaryExpression<'_>) -> String {
    let operator = unary.operator.as_str();
    let space = if operator.chars().all(char::is_alphabetic) {
        " "
    } else {
        ""
    };
    format!("({operator}{space}{})", find(&unary.argument, true))
}

/// An increment or decrement, prefix or postfix.
fn render_update(update: &UpdateExpression<'_>) -> String {
    let target = render_simple_target(&update.argument);
    let operator = update.operator.as_str();
    if update.prefix {
        format!("({operator}{target})")
    } else {
        format!("({target}{operator})")
    }
}

/// Literals, arrays, templates and object literals.
fn render_literal(expression: &Expression<'_>) -> Option<String> {
    Some(match expression {
        Expression::StringLiteral(literal) => format!("\"{}\"", literal.value),
        Expression::NumericLiteral(literal) => crate::number_to_string::format(literal.value),
        Expression::BooleanLiteral(literal) => literal.value.to_string(),
        Expression::NullLiteral(_) => "null".into(),
        Expression::RegExpLiteral(literal) => {
            format!("/{}/{}", literal.regex.pattern.text, literal.regex.flags)
        }
        Expression::ArrayExpression(array) => render_array(array),
        Expression::TemplateLiteral(template) => render_template(template),
        Expression::ObjectExpression(object) => {
            format!("{{{}}}", INTERMEDIATE_VALUE.repeat(object.properties.len()))
        }
        _ => return None,
    })
}

/// An array literal: its elements, each printed, with holes empty and spreads as `(...x)`.
fn render_array(array: &ArrayExpression<'_>) -> String {
    let parts: Vec<String> = array
        .elements
        .iter()
        .map(|element| match element {
            ArrayExpressionElement::Elision(_) => String::new(),
            ArrayExpressionElement::SpreadElement(spread) => {
                format!("(...{})", find(&spread.argument, true))
            }
            element => element
                .as_expression()
                .map_or_else(String::new, |value| find(value, true)),
        })
        .collect();
    format!("[{}]", parts.join(","))
}

/// A template: without substitutions it is a string literal to V8; one with them prints its
/// substitutions.
fn render_template(template: &TemplateLiteral<'_>) -> String {
    if template.expressions.is_empty() {
        return template
            .quasis
            .first()
            .and_then(|quasi| quasi.value.cooked)
            .map_or_else(String::new, |cooked| format!("\"{cooked}\""));
    }
    template
        .expressions
        .iter()
        .map(|expression| find(expression, true))
        .collect()
}

/// A member: `object.name` for a name or string key, `object[key]` for any other key.
fn render_member(member: &MemberExpression<'_>) -> String {
    let dot = |optional: bool| if optional { "?." } else { "." };
    match member {
        MemberExpression::StaticMemberExpression(member) => {
            format!(
                "{}{}{}",
                find(&member.object, true),
                dot(member.optional),
                member.property.name
            )
        }
        MemberExpression::ComputedMemberExpression(member) => match &member.expression {
            Expression::StringLiteral(key) => {
                format!(
                    "{}{}{}",
                    find(&member.object, true),
                    dot(member.optional),
                    key.value
                )
            }
            key => format!(
                "{}{}[{}]",
                find(&member.object, true),
                if member.optional { "?." } else { "" },
                find(key, true)
            ),
        },
        MemberExpression::PrivateFieldExpression(member) => {
            let open = if member.optional { "?.[" } else { "[" };
            format!(
                "{}{open}#{}]",
                find(&member.object, true),
                member.field.name
            )
        }
    }
}

/// An update's target, printed as a member or name.
fn render_simple_target(target: &SimpleAssignmentTarget<'_>) -> String {
    match target {
        SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) => {
            identifier.name.to_string()
        }
        target => target
            .as_member_expression()
            .map_or_else(|| INTERMEDIATE_VALUE.to_owned(), render_member),
    }
}
