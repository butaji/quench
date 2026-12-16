//! A JSDoc type as TypeScript: Closure's spellings rewritten, then parsed as the TypeScript
//! node the same text would hold. A type that still needs a JSDoc-only node (`T?` nested in a
//! generic) is not TypeScript: it declares nothing, as a type the grammar rejects does.

use crate::compile::ast_visit::{self, AstInterests, AstKind, AstVisitor, WalkControl};
use oxc_allocator::{Allocator, Box as ArenaBox};
use oxc_ast::ast::*;
use oxc_span::{SourceType, Span};

/// The TypeScript spelling of a JSDoc type expression: Closure's `*`, `?T`, `T?`, `!T`, `T!`, `T=`, `...T`,
/// `Array.<T>` and `function(…)` rewritten; everything else is TypeScript already.
pub(super) fn typescript_spelling(ty: &str) -> String {
    let ty = ty.trim();
    if matches!(ty, "" | "*" | "?") {
        return "any".into();
    }
    if let Some((rest, (open, close))) = CLOSURE_AFFIXES.iter().find_map(|affix| affix.strip(ty)) {
        return format!("{open}{}{close}", typescript_spelling(rest));
    }
    if ty.starts_with("function(") {
        return "(...args: any[]) => any".into();
    }
    ty.replace(".<", "<")
}

/// Which end of a type a Closure affix sits at.
#[derive(Clone, Copy)]
enum Side {
    Prefix,
    Suffix,
}

/// A Closure affix and the TypeScript text it wraps the rest of the type in.
struct ClosureAffix {
    side: Side,
    affix: &'static str,
    wrap: (&'static str, &'static str),
}

impl ClosureAffix {
    /// The type without the affix and its wrap, where the type carries it.
    fn strip<'a>(&self, ty: &'a str) -> Option<(&'a str, (&'static str, &'static str))> {
        match self.side {
            Side::Prefix => ty.strip_prefix(self.affix),
            Side::Suffix => ty.strip_suffix(self.affix),
        }
        .map(|rest| (rest, self.wrap))
    }
}

/// Closure's affixes, in the order they are tried: `...T`, `?T`, `!T`, `T?`, `T!`, `T=`.
const CLOSURE_AFFIXES: [ClosureAffix; 6] = [
    ClosureAffix {
        side: Side::Prefix,
        affix: "...",
        wrap: ("(", ")[]"),
    },
    ClosureAffix {
        side: Side::Prefix,
        affix: "?",
        wrap: ("(", ") | null"),
    },
    ClosureAffix {
        side: Side::Prefix,
        affix: "!",
        wrap: ("", ""),
    },
    ClosureAffix {
        side: Side::Suffix,
        affix: "?",
        wrap: ("(", ") | null"),
    },
    ClosureAffix {
        side: Side::Suffix,
        affix: "!",
        wrap: ("", ""),
    },
    ClosureAffix {
        side: Side::Suffix,
        affix: "=",
        wrap: ("(", ") | undefined"),
    },
];

/// Parses `snippet`, TypeScript, into the arena: its first statement, where it parsed without error
/// and holds no JSDoc-only type, which the parser accepts and TypeScript's checks reject.
pub(super) fn parse_statement<'a>(
    allocator: &'a Allocator,
    snippet: String,
) -> Option<Statement<'a>> {
    let text = allocator.alloc_str(&snippet);
    let mut parsed =
        oxc_parser::Parser::new(allocator, text, SourceType::mjs().with_typescript(true)).parse();
    if !parsed.diagnostics.is_empty()
        || parsed.stack_exhausted
        || parsed.program.body.len() != 1
        || holds_jsdoc_type(&parsed.program)
    {
        return None;
    }
    parsed.program.body.pop()
}

/// The annotation `: T` for the JSDoc type `ty`.
pub(super) fn annotation<'a>(
    allocator: &'a Allocator,
    ty: &str,
) -> Option<ArenaBox<'a, TSTypeAnnotation<'a>>> {
    let Statement::VariableDeclaration(mut declaration) =
        parse_statement(allocator, format!("let _: {};", typescript_spelling(ty)))?
    else {
        return None;
    };
    declaration.declarations.first_mut()?.type_annotation.take()
}

/// The type parameters `<T, U>` `@template` names.
pub(super) fn type_parameters<'a>(
    allocator: &'a Allocator,
    names: &[&str],
) -> Option<ArenaBox<'a, TSTypeParameterDeclaration<'a>>> {
    let Statement::FunctionDeclaration(mut function) = parse_statement(
        allocator,
        format!("function _<{}>() {{}}", names.join(", ")),
    )?
    else {
        return None;
    };
    function.type_parameters.take()
}

/// `type Name = T;`, at the comment's span so each alias has a declaration start of its own.
pub(super) fn type_alias<'a>(
    allocator: &'a Allocator,
    name: &str,
    ty: &str,
    span: Span,
) -> Option<Statement<'a>> {
    let mut statement = parse_statement(
        allocator,
        format!("type {name} = {};", typescript_spelling(ty)),
    )?;
    let Statement::TSTypeAliasDeclaration(alias) = &mut statement else {
        return None;
    };
    alias.span = span;
    Some(statement)
}

/// Whether `program` holds a type only JSDoc spells (`T?`, `!T`, a bare `?`).
fn holds_jsdoc_type(program: &Program<'_>) -> bool {
    struct JsdocTypeFinder;
    impl<'a> AstVisitor<'a> for JsdocTypeFinder {
        fn interests(&self) -> AstInterests {
            AstInterests::visit(&[AstKind::TSType])
        }

        fn visit_ts_type(&mut self, ty: &TSType<'a>) -> WalkControl {
            WalkControl::stop_if(matches!(
                ty,
                TSType::JSDocNullableType(_)
                    | TSType::JSDocNonNullableType(_)
                    | TSType::JSDocUnknownType(_)
            ))
        }
    }
    ast_visit::visit_program(&mut JsdocTypeFinder, program)
}
