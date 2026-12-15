//! Expression compilation: regexp literals.

use super::*;

impl FunctionCompiler<'_, '_> {
    /// A regexp literal; `receiver` when its only use is the receiver of a `test` or `exec`
    /// call, which lets every evaluation share one object (`RegExpLiteralSite::receiver`).
    pub(in crate::compile::ast) fn regexp_literal(
        &mut self,
        value: &oxc_ast::ast::RegExpLiteral<'_>,
        receiver: bool,
    ) -> Register {
        self.regexp_literal_site_value(value, receiver, None)
    }

    /// A regexp literal that is the first argument of a `replace`/`match`/`search`/`split`
    /// call whose callee register `callee` holds (`FunctionCompiler::regexp_argument_call`): the
    /// instruction names it, so the site may share one object while that callee is the
    /// realm's String method (`Vm::regexp_literal_argument_of`).
    pub(in crate::compile::ast) fn regexp_argument_literal(
        &mut self,
        value: &oxc_ast::ast::RegExpLiteral<'_>,
        callee: Register,
    ) -> Register {
        self.regexp_literal_site_value(value, false, Some(callee))
    }

    pub(super) fn regexp_literal_site_value(
        &mut self,
        value: &oxc_ast::ast::RegExpLiteral<'_>,
        receiver: bool,
        callee: Option<Register>,
    ) -> Register {
        let pattern = self
            .owner
            .constant(Constant::String(value.regex.pattern.text.as_str().into()));
        let mut flags = String::new();
        for (flag, bit) in [
            ('d', RegExpFlags::D),
            ('g', RegExpFlags::G),
            ('i', RegExpFlags::I),
            ('m', RegExpFlags::M),
            ('s', RegExpFlags::S),
            ('u', RegExpFlags::U),
            ('v', RegExpFlags::V),
            ('y', RegExpFlags::Y),
        ] {
            if value.regex.flags.contains(bit) {
                flags.push(flag);
            }
        }
        let flags = self.owner.constant(Constant::String(flags.into()));
        let site = self.owner.regexp_literal_site(pattern, flags, receiver);
        let destination = self.reg();
        self.emit(
            Op::CreateRegExpLiteral,
            destination,
            crate::bytecode::encode_optional_register(callee),
            Register::from_raw(0),
            site,
        );
        destination
    }
}
