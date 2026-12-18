//! dev-clif: the QuenchCode op Blocks (qc/ops/*.qc) printed as Cranelift IR and compiled in memory.
//!
//! The same Blocks `qc_ops!` prints as Rust, read by the same reader into the same model
//! (`qc-macro/src/defop/model.rs`, included by path), printed by a second algebra: one rule per
//! Block form (`form.rs`), per primitive kind (`call.rs`) and per leaf (`cx.rs`), none per op.
//! Editing a Block and recompiling takes milliseconds, with no rustc. A dev tool: the release
//! binary never links it.

#[path = "../../qc-macro/src/defop/model.rs"]
#[allow(dead_code)]
mod model;
#[path = "../../src/qc/reader.rs"]
#[allow(dead_code)]
mod reader;
#[path = "../../src/tree.rs"]
#[allow(dead_code)]
mod tree;
#[path = "../../src/value.rs"]
#[allow(dead_code)]
mod value;

mod call;
mod cx;
mod form;
mod host;
mod jit;

pub use host::{Field, Host, HostShim, Layout};
pub use jit::Compiled;

use tree::Tree;

pub type R<T> = Result<T, String>;

fn sym(t: &Tree) -> R<&str> {
    model::sym(t)
}

fn list(t: &Tree) -> R<&[Tree]> {
    model::list(t)
}

fn int(t: &Tree) -> R<i64> {
    match t {
        Tree::Int(n) => Ok(*n),
        other => Err(format!("expected an integer, got {other:?}")),
    }
}

/// The code compiled from `sources` (the text of each `.qc` file, in order) and the module that
/// owns its memory: keep the image alive as long as the code runs.
pub struct Image {
    pub compiled: Compiled,
    _module: cranelift_jit::JITModule,
}

pub fn compile(host: &Host, sources: &[Vec<u8>]) -> R<Image> {
    let mut forms = Vec::new();
    for src in sources {
        forms.extend(reader::read_all(src)?);
    }
    let prog = model::Program::read(&forms)?;
    let (compiled, module) = jit::Jit::new()?.compile(host, &prog)?;
    Ok(Image { compiled, _module: module })
}
