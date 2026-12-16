//! Lua 5.4 front end: lexer, parser and AST. It depends on no runtime crate, so a language
//! core can lower [`ast`] without pulling in the runtime.

pub mod ast;
mod error;
mod lexer;
mod parser;

pub use error::{LuaError, LuaErrorKind};
pub use lexer::grammar as numeral;
pub use lexer::push_extended_utf8;
pub use lexer::{Keyword, Punct};
pub use parser::parse_chunk;
