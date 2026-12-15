//! The same receiver and argument facts name direct stencils at generation and lookup.
use super::DirectArgs;
use std::fmt::Write;

/// How a direct row binds the callee's `this`: the receiver as it is (strict), boxed or the
/// global for nullish (sloppy), or none for an arrow, whose body reads its environment's (lexical).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThisRow {
    Strict,
    Sloppy,
    Lexical,
}

impl ThisRow {
    pub(super) fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Strict => ("strict", "STRICT"),
            Self::Sloppy => ("sloppy", "SLOPPY"),
            Self::Lexical => ("lexical", "LEXICAL"),
        }
    }

    pub(super) fn write_symbol(self, out: &mut String, args: DirectArgs, checked: bool) {
        let (argc, placed) = args.parts();
        write!(out, "call_direct_a{argc}_").unwrap();
        out.push_str(self.names().0);
        if !checked {
            out.push_str("_unchecked");
        }
        if !placed {
            out.push_str("_window");
        }
    }
}

/// The symbol of the reload row of the pinned place with library code `place`.
pub fn reload(place: u8) -> String {
    format!("reload_{place}")
}
