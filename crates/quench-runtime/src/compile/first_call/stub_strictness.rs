/// Whether a first-call stub is strict: inherited, or its own body has a `"use strict"` directive.
pub(super) fn forwarding_stub_strict(
    function: &oxc_ast::ast::Function<'_>,
    inherited: bool,
) -> bool {
    inherited
        || function.body.as_ref().is_some_and(|body| {
            body.directives
                .iter()
                .any(|directive| directive.directive == "use strict")
        })
}
