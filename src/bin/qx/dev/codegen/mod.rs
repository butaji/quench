//! The natively compiled QuenchCode programs, printed as Rust text: `qx gen` writes one module per
//! program to `src/qc/native/NAME.rs`, which rustc and LLVM compile with the core. Each QuenchCode
//! function becomes a Rust function over `Value` and `Vm`. The modules:
//!
//! - `program`: a whole program's expansion (its constants, top-level forms, functions, closure
//!   dispatch, `install`), from the facts `qc/rust-facts.qc` proves about it (`ql::qc::rust_ops::analyze`);
//! - `emit`: the emitter's state, and the Rust function each QuenchCode function becomes;
//! - `forms`, `goto`, `ops`, `values`: the forms' Rust, `label`/`goto`, the operators, varargs;
//! - `defop`: the ops' Blocks (`qc/ops/*.qc`) that operators inline; `tokens`: the token builder.
//!
//! The primitives of a program are `for_primitives!`'s list in `src/qc/primitives.rs`, read here.

mod defop;
mod emit;
mod forms;
mod goto;
mod ops;
mod program;
mod tokens;
mod values;

use std::path::PathBuf;

use proc_macro2::{TokenStream, TokenTree};

use emit::R;
use super::tree;

/// The checked-in copies of the generated modules: `src/qc/native/NAME.rs`.
pub const OUTPUT_DIR: &str = "src/qc/native";
/// The standard library's files, in load order: its primitives' declarations first.
const STDLIB_FILES: &[&str] = &["qc/lib/prims.qc", "qc/lib/args.qc", "qc/lib/math.qc", "qc/lib/base.qc", "qc/lib/table.qc", "qc/lib/string.qc", "qc/lib/sort.qc"];
/// `luaparse`'s primitives, named by hand in its module.
const PARSE_PRIMS: &[(&str, &str)] = &[
    ("fail", "qc::primitives::fail"),
    ("str-byte", "lib::prim::string::byte"),
    ("str-sub", "lib::prim::string::sub"),
    ("str-len", "lib::prim::string::len"),
    ("str-span", "lib::prim::string::span"),
    ("str-cspan", "lib::prim::string::cspan"),
    ("str-char", "lib::prim::string::char"),
    ("str-join", "lib::prim::string::join"),
    ("to-str", "lib::prim::string::to_str"),
    ("to-number", "lib::prim::base::to_number"),
    ("integer?", "lib::prim::num::is_integer"),
];

/// The primitives a program names.
enum Prims {
    /// Every primitive of `for_primitives!`.
    All,
    /// Its own `defprim` forms declare them.
    Own,
    /// These.
    Named(&'static [(&'static str, &'static str)]),
}

/// A natively compiled program: its module (`src/qc/native/NAME.rs`), its slot in `native::Program`,
/// its files, and its primitives.
struct Module {
    name: &'static str,
    slot: &'static str,
    files: &'static [&'static str],
    prims: Prims,
}

const MODULES: &[Module] = &[
    Module { name: "luagen", slot: "LuaGen", files: &[ql::qc::mix::project::LUA_COMPILER_PATH], prims: Prims::All },
    Module { name: "luaparse", slot: "LuaParse", files: &["qc/parse.qc", "qc/lua-grammar.qc"], prims: Prims::Named(PARSE_PRIMS) },
    Module { name: "stdlib", slot: "Stdlib", files: STDLIB_FILES, prims: Prims::Own },
    Module { name: "emit", slot: "Emit", files: &[ql::qc::rust_ops::KERNEL_SOURCE, "qc/qc-emit.qc"], prims: Prims::All },
    Module { name: "forms", slot: "Forms", files: &["tests/data/qc/forms.qc"], prims: Prims::All },
    Module { name: "values", slot: "Values", files: &["tests/data/qc/values.qc"], prims: Prims::All },
];

/// A source's path under the crate root.
pub fn source_path(path: &str) -> PathBuf {
    ql::root().join(path)
}

/// The checked-in copy of module `name`.
fn output_path(name: &str) -> PathBuf {
    source_path(&format!("{OUTPUT_DIR}/{name}.rs"))
}

/// The inputs of a module's text, crate-relative: its files, the ops' files it expands with, and the
/// primitives' list when it takes them all.
fn inputs(m: &Module) -> Vec<&str> {
    let prims = matches!(m.prims, Prims::All).then_some("src/qc/primitives.rs");
    m.files.iter().copied().chain(ql::qc::rust_ops::SOURCES.iter().copied()).chain([ql::qc::rust_ops::ANALYSIS]).chain(prims).collect()
}

/// The Rust text of a module, as rustfmt formats it, with its header and stamp.
fn render(m: &Module, stamp: &str) -> R<String> {
    let prims = match m.prims {
        Prims::All => all_primitives()?,
        Prims::Own => Vec::new(),
        Prims::Named(list) => list.iter().map(|&(n, f)| (n.to_string(), f.to_string())).collect(),
    };
    let mut pieces: Vec<String> = program::expand(m.files, prims)?.iter().map(ToString::to_string).collect();
    let sources: String = m.files.iter().map(|f| format!("(\"{f}\", include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{f}\"))),")).collect();
    pieces[0] = format!("const SLOT: usize = super::Program::{} as usize;\npub const SOURCES: &[(&str, &str)] = &[{sources}];\n{}", m.slot, pieces[0]);
    ql::qc::rust_ops::format_pieces(&pieces).map(|f| format!("{}{f}", ql::qc::rust_ops::header("qc/ (its `SOURCES`)", stamp)))
}

/// The primitives of `for_primitives!` (`src/qc/primitives.rs`): each QuenchCode name with its
/// Rust function, in the macro's order. The macro's body is `$m! { extra... ; "name" function, ... }`,
/// its groups flattened: a name is a string, its function the tokens up to the next comma.
fn all_primitives() -> R<Vec<(String, String)>> {
    let path = source_path("src/qc/primitives.rs");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: TokenStream = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
    let top: Vec<TokenTree> = file.into_iter().collect();
    let at = top.windows(3).position(|w| matches!(w, [TokenTree::Ident(m), TokenTree::Punct(b), TokenTree::Ident(n)] if m == "macro_rules" && b.as_char() == '!' && n == "for_primitives"));
    let body = match at.map(|i| &top[i + 3]) {
        Some(TokenTree::Group(g)) => g.stream(),
        _ => return Err(format!("{}: no for_primitives macro", path.display())),
    };
    let mut flat = Vec::new();
    flatten(body, &mut flat);
    let semi = flat.windows(2).position(|w| matches!((&w[0], &w[1]), (TokenTree::Punct(p), TokenTree::Literal(_)) if p.as_char() == ';'));
    let list = &flat[semi.ok_or("for_primitives: no list")? + 1..];
    let mut prims: Vec<(String, String)> = Vec::new();
    for tt in list {
        match tt {
            TokenTree::Literal(l) => prims.push((l.to_string().trim_matches('"').to_string(), String::new())),
            TokenTree::Punct(p) if p.as_char() == ',' => {}
            TokenTree::Ident(i) => prims.last_mut().ok_or("for_primitives: a name is expected")?.1.push_str(&i.to_string()),
            TokenTree::Punct(p) => prims.last_mut().ok_or("for_primitives: a name is expected")?.1.push(p.as_char()),
            TokenTree::Group(_) => unreachable!("flattened"),
        }
    }
    Ok(prims)
}

/// `tokens` with every group's tokens in its place, in order.
fn flatten(tokens: TokenStream, out: &mut Vec<TokenTree>) {
    for tt in tokens {
        match tt {
            TokenTree::Group(g) => flatten(g.stream(), out),
            tt => out.push(tt),
        }
    }
}

/// Writes the modules whose inputs changed (`qx gen`).
pub fn write_all() -> R<()> {
    for m in MODULES {
        let path = output_path(m.name);
        let stamp = ql::qc::rust_ops::stamp(&inputs(m), &tree::text)?;
        if !ql::qc::rust_ops::is_current(&path, &stamp) {
            let text = render(m, &stamp)?;
            std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stale module fails here: `qx gen` rewrites it.
    #[test]
    fn native_modules_are_current() {
        for m in MODULES {
            let stamp = ql::qc::rust_ops::stamp(&inputs(m), &tree::text).expect("stamp");
            assert!(ql::qc::rust_ops::is_current(&output_path(m.name), &stamp), "{} is stale: run `qx gen`", output_path(m.name).display());
        }
    }
}
