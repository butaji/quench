//! Class members at admission: signature-only members move to the declared environment, and
//! parameter properties become constructor assignments.
use super::*;

impl<'a> Admit<'a, '_> {
    /// Class members: signature-only ones move to the declared environment; parameter
    /// properties become `this.x = x;` at the constructor's start (after its root
    /// `super(…)` call when derived), their annotations kept on their parameters.
    pub(super) fn class_members(&mut self, class: &mut Class<'a>) {
        let declared = &mut *self.declarations;
        class.body.body.retain(|element| {
            if !signature_member(element) {
                return true;
            }
            let name = element.property_key().and_then(PropertyKey::static_name);
            declared.declare(DeclaredKind::ClassMember, name.as_deref(), element.span());
            false
        });
        let derived = class.heritage.is_some();
        for element in class.body.body.iter_mut() {
            let ClassElement::MethodDefinition(method) = element else {
                continue;
            };
            if !method.kind.is_constructor() {
                continue;
            }
            let names = parameter_properties(&mut method.value.params);
            let span = method.value.params.span;
            let Some(body) = method.value.body.as_mut().filter(|_| !names.is_empty()) else {
                continue;
            };
            let at = if derived {
                root_super_call(body).map_or(0, |index| index + 1)
            } else {
                0
            };
            for (offset, statement) in
                module_ast::parameter_assignments(self.allocator, &names, span)
                    .into_iter()
                    .enumerate()
            {
                body.statements.insert(at + offset, statement);
            }
        }
    }
}

pub(super) fn signature_member(element: &ClassElement<'_>) -> bool {
    match element {
        ClassElement::MethodDefinition(method) => method.value.body.is_none(),
        ClassElement::PropertyDefinition(property) => {
            property.declare
                || property.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition
        }
        ClassElement::AccessorProperty(accessor) => {
            accessor.r#type == AccessorPropertyType::TSAbstractAccessorProperty
        }
        ClassElement::TSIndexSignature(_) => true,
        ClassElement::StaticBlock(_) => false,
    }
}

/// The parameter properties' names in order, their modifiers consumed (the declared
/// type stays on the parameter). A decorated one stays for the decorator check.
pub(super) fn parameter_properties(params: &mut FormalParameters<'_>) -> Vec<String> {
    let mut names = Vec::new();
    for parameter in params.items.iter_mut() {
        let modified =
            parameter.accessibility.is_some() || parameter.readonly || parameter.r#override;
        if !modified || !parameter.decorators.is_empty() {
            continue;
        }
        let Some(name) = parameter.pattern.get_identifier_name() else {
            continue;
        };
        parameter.accessibility = None;
        parameter.readonly = false;
        parameter.r#override = false;
        names.push(name.to_string());
    }
    names
}

pub(super) fn root_super_call(body: &FunctionBody<'_>) -> Option<usize> {
    body.statements.iter().position(|statement| matches!(statement,
        Statement::ExpressionStatement(expression) if matches!(expression.expression.without_parentheses(),
            Expression::CallExpression(call) if matches!(call.callee, Expression::Super(_)))))
}
