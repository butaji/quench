//! What a type-level name denotes: the kinds `TypeNames` keeps for each name it declares.

use oxc_ast::ast::TSType;

/// What a type-level name denotes.
#[derive(Clone, Copy)]
pub(in crate::compile) enum Named<'a> {
    /// A type alias, by its type annotation. An alias with type parameters is `open`: its body
    /// depends on the arguments, so no expansion is a fact.
    Alias {
        annotation: &'a TSType<'a>,
        open: bool,
    },
    /// An interface: an object or a function (a primitive satisfies it only structurally).
    Interface,
    /// A class, by its span start (the key `DeclaredField::class_start` uses): an object.
    Class(u32),
    /// An enum, by the language types its members hold.
    Enum(u16),
    /// A top-level name of the program resolved when it loaded (`TypeNames::resolved`), by its language
    /// bits, whether it is an alias (open with type arguments), and the class's span start.
    Resolved {
        languages: u16,
        alias: bool,
        class: Option<u32>,
    },
    /// Denotes nothing this pass knows.
    Unknown,
}
