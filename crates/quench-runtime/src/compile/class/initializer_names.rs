use super::*;

/// The names a function initializer's parameters bind (none for any other expression).
pub(super) fn function_parameter_names<'a>(initializer: &Expression<'a>) -> Vec<&'a str> {
    let params = match initializer {
        Expression::ArrowFunctionExpression(arrow) => Some(&arrow.params),
        Expression::FunctionExpression(function) => Some(&function.params),
        _ => None,
    };
    params
        .into_iter()
        .flat_map(|params| {
            params
                .items
                .iter()
                .flat_map(|param| param.pattern.get_binding_identifiers())
                .chain(
                    params
                        .rest
                        .iter()
                        .flat_map(|rest| rest.rest.argument.get_binding_identifiers()),
                )
        })
        .map(|binding| binding.name.as_str())
        .collect::<Vec<_>>()
}
