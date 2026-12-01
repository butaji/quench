use super::*;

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

impl Compiler<'_> {
    /// Sets the stub's `length` to the formal parameters' expected argument count.
    pub(in crate::compile) fn set_stub_length(&mut self, id: u32, params: &FormalParameters<'_>) {
        if let Some(stub) = self.functions.get_mut(id) {
            stub.length = Self::formal_length(params) as u16;
        }
    }
}
