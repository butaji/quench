use super::*;

pub(in crate::compile) fn strict_binding_early_error(
    program: &Program<'_>,
    inherited_strict: bool,
) -> Option<String> {
    let strict = inherited_strict
        || program
            .directives
            .iter()
            .any(|directive| directive.directive == "use strict");
    validate_strict_statements(&program.body, strict)
}

pub(in crate::compile) fn strict_octal_numeric_early_error(
    program: &Program<'_>,
) -> Option<String> {
    ast_visit::visit_program(&mut StrictOctalNumericEarlyError, program)
        .then(|| "SyntaxError: legacy octal literal is not allowed in strict mode".into())
}

struct StrictOctalNumericEarlyError;

impl<'a> AstVisitor<'a> for StrictOctalNumericEarlyError {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[AstKind::NumericLiteral])
    }

    fn visit_numeric_literal(&mut self, literal: &oxc_ast::ast::NumericLiteral<'a>) -> WalkControl {
        let Some(raw) = literal.raw.as_ref().map(|raw| raw.as_str()) else {
            return WalkControl::Continue;
        };
        let bytes = raw.as_bytes();
        WalkControl::stop_if(
            bytes.len() > 1
                && bytes[0] == b'0'
                && bytes[1].is_ascii_digit()
                && bytes.iter().all(u8::is_ascii_digit),
        )
    }
}
