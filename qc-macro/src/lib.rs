//! QuenchCode compiled ahead of time. `qc_program! { "a.qc", "b.qc" ; "prim" function, ... }`
//! reads the program (its files in order) at expansion time and expands to Rust items: each QuenchCode function a Rust
//! function over `Value` and `Vm`, which rustc and LLVM then compile (fat LTO) with the core.
//!
//! The expansion is built as token trees from the QuenchCode source tree (the reader is the
//! crate's own, included by path); no Rust text is printed or parsed. It defines:
//! - `install(vm)`: makes the program's constants (pinned in the VM), runs its top-level
//!   forms and returns the last one's value;
//! - `K`, the program's constants, and one `f_N` / `l_N` pair per function;
//! - `dispatch`, from a closure's function index to its entry, and the `__call` native that makes
//!   the program's closures callable from bytecode and Lua.

#[path = "../../src/qc/expand/mod.rs"]
#[allow(dead_code)]
mod expand;
#[path = "../../src/op.rs"]
#[allow(dead_code)]
mod op;
#[path = "../../src/qc/reader.rs"]
#[allow(dead_code)]
pub(crate) mod reader;

// Shared expander tests use the runtime's module paths.
#[cfg(test)]
#[path = "../../src/qc/mutations.rs"]
pub(crate) mod mutations;
#[cfg(test)]
mod qc {
    pub(crate) use super::{mutations, reader};
}
#[path = "../../src/hash.rs"]
mod hash;
#[path = "../../src/block/mod.rs"]
#[allow(dead_code)]
mod block;

mod defop;
mod emit;
mod facts;
mod forms;
mod goto;
mod ops;
mod program;
mod single;
mod tokens;
mod values;

use proc_macro::{TokenStream, TokenTree};

/// The parsed invocation: the program's paths and the primitives (name, Rust function).
struct Input {
    paths: Vec<String>,
    prims: Vec<(String, String)>,
}

fn string_literal(tt: &TokenTree) -> Option<String> {
    let TokenTree::Literal(l) = tt else { return None };
    let s = l.to_string();
    s.strip_prefix('"')?.strip_suffix('"').map(str::to_string)
}

fn parse(input: TokenStream) -> Result<Input, String> {
    let tts: Vec<TokenTree> = input.into_iter().collect();
    let end = tts.iter().position(|tt| matches!(tt, TokenTree::Punct(p) if p.as_char() == ';')).unwrap_or(tts.len());
    let paths: Vec<String> = tts[..end].iter().filter_map(string_literal).collect();
    if paths.is_empty() {
        return Err("qc_program!: expected the program's paths".into());
    }
    let mut prims: Vec<(String, String)> = Vec::new();
    for tt in &tts[end..] {
        if let Some(name) = string_literal(tt) {
            prims.push((name, String::new()));
        } else if let TokenTree::Ident(segment) = tt {
            let Some((_, f)) = prims.last_mut() else { return Err("qc_program!: expected a primitive's name".into()) };
            if !f.is_empty() {
                f.push_str("::");
            }
            f.push_str(&segment.to_string());
        }
    }
    if let Some((name, _)) = prims.iter().find(|(_, f)| f.is_empty()) {
        return Err(format!("qc_program!: primitive \"{name}\" has no function"));
    }
    Ok(Input { paths, prims })
}

#[proc_macro]
pub fn qc_program(input: TokenStream) -> TokenStream {
    match parse(input).and_then(|i| program::expand(&i.paths, i.prims)) {
        Ok(ts) => ts,
        Err(e) => compile_error(&e),
    }
}

fn compile_error(msg: &str) -> TokenStream {
    tokens::t().id("compile_error").p("!").paren(tokens::t().lit(proc_macro::Literal::string(msg))).p(";").into()
}

/// `qc_ops!()`: the interpreter's handlers printed from their Block definitions
/// (`defop::SOURCES`).
#[proc_macro]
pub fn qc_ops(_input: TokenStream) -> TokenStream {
    match defop::expand() {
        Ok(ts) => ts,
        Err(e) => compile_error(&e),
    }
}

/// `qc_prims!()`: the primitives' Rust functions, printed from the bodies of their `defprim` rows
/// in `qc/ops/prims.qc` (`defop/prim.rs`), in the module the invocation is in.
#[proc_macro]
pub fn qc_prims(_input: TokenStream) -> TokenStream {
    match defop::expand_prims() {
        Ok(ts) => ts,
        Err(e) => compile_error(&e),
    }
}
