//! The QuenchCode op Blocks (qc/ops/*.qc) printed as Cranelift IR and compiled in memory.
//!
//! The native printer (`qx gen`) and Cranelift share the Block model in `crate::op::model`.
//! The Rust interpreter handlers come from the same op forms via `qc/rust-ops.qc`.
//! Cranelift has one rule per Block form, primitive kind and operand leaf.

pub use crate::op::model;

use crate::qc::reader;
use crate::block;

mod call;
pub mod code;
mod cx;
pub mod image;
pub mod print;
mod form;
pub mod qc;
mod host;
mod jit;
pub mod live;
pub mod region;
mod word;

pub use host::{Field, Host, HostCallee, Layout};
pub use model::Program;
pub use image::{IMAGE_MAGIC, link_shims, map_image};

pub type R<T> = Result<T, String>;

/// The heads of the constant forms `(offset-of TYPE FIELD)` and `(size-of TYPE)`.
const OFFSET_OF: &str = "offset-of";
const SIZE_OF: &str = "size-of";

impl Program {
    /// Calls `out` with the operand leaves `(KIND FIELD ...)` of `b` (kind k, j, s, r ...), in order.
    pub(crate) fn leaves(&self, b: block::Ref, out: &mut dyn FnMut(&str, &str)) {
        let Some(items) = self.b.list(b) else { return };
        match (self.b.form(b), items) {
            // `(let (NAME VALUE) BODY)`: the binding names a value, it is no leaf.
            (Some(("let", &[binding, body])), _) => {
                self.b.list(binding).unwrap_or_default().iter().skip(1).for_each(|&v| self.leaves(v, out));
                self.leaves(body, out);
            }
            (Some((kind, &[field, ..])), _) if kind.len() == 1 && self.b.sym(field).is_some() => {
                out(kind, self.b.sym(field).unwrap_or_default());
            }
            _ => items.iter().for_each(|&i| self.leaves(i, out)),
        }
    }
}

/// The program of `sources` (the text of each `.qc` file, in order): its ops' Blocks, instantiated.
pub fn read(sources: &[Vec<u8>]) -> R<Program> {
    read_with_forms(sources).map(|(prog, _)| prog)
}

/// Reads sources once, returning the program and its top-level forms in the program's store.
/// Callers that need to transport those forms elsewhere can use `Blocks::copy` without reparsing.
pub(crate) fn read_with_forms(sources: &[Vec<u8>]) -> R<(Program, Vec<crate::block::Ref>)> {
    let (mut b, mut forms) = (block::Blocks::default(), Vec::new());
    for src in sources {
        let file = reader::read_all(&mut b, src)?;
        forms.extend_from_slice(b.items(file.payload()));
    }
    let prog = Program::read(b, &forms)?;
    Ok((prog, forms))
}

/// Compiles `prog`'s handlers into the global code arena: the address of each handler, in the
/// host's order. The code stays there for the process's life.
pub fn compile(host: &Host, prog: &Program) -> R<Vec<usize>> {
    Ok(jit::Jit::new(host)?.compile(host, prog, &mut code::global())?.0)
}

/// The code image of `prog`'s handlers for address `base` (`image::emit`).
pub fn emit(host: &Host, prog: &Program, base: usize) -> R<Vec<u8>> {
    image::emit(base, host.handlers.len(), |arena| jit::Jit::new(host)?.compile(host, prog, arena))
}
