//! The ops' Block definitions (`qc/ops/*.qc`) as the native QuenchCode printer reads them (the
//! primitives' bodies are printed by `qc/rust-prims.qc`). The interpreter's handlers are not printed here: `qc/rust-ops.qc` prints them
//! to `src/vm/ops_gen.rs` (`qx gen`). The program is data:
//!
//! - `(defprim NAME KIND RUST-FUNCTION COST [BODY])`: a primitive block, the leaf every op is
//!   composed of, with the machine body `qc/unfold-prims.qc` unfolds (the Cranelift printer);
//! - `(defword (NAME PARAM...) EXPR)`: a machine word a prim body uses;
//! - `(defblock (NAME PARAM...) BLOCK)`: a named Block, inlined by `(call NAME ARG...)`;
//! - `(defop (FAMILY PARAM...) BLOCK (OP ARG...)...)`: one op per row, its PARAMs bound to the
//!   row's ARGs (a family without rows is the op FAMILY itself).

mod leaf;
#[path = "../../../src/clif/model.rs"]
pub mod model;
/// The ops' files, in the order their forms are read: the one list the native printer and `qx gen`
/// (`src/qc/rust_ops.rs`, which includes it by path) read them by.
#[path = "sources.rs"]
pub mod sources;
pub mod native;

use proc_macro::Literal;

use crate::block::Blocks;
use crate::emit::R;
use crate::reader::read_all;
use crate::tokens::{T, t};

pub use model::{Kind, Program};

/// The typed payload decode of a coded call, as the native printer writes it.
fn decode(o: &T, ty: T) -> T {
    t().p("<").add(ty).id("as").path(&["crate", "vm", "wire", "Decode"]).p(">").p("::").id("decode").paren(t().id("c").p(",").p("&").add(o.clone()))
}

/// The ops program, and `const NAME: &str`, its sources' text (which makes them inputs of the
/// expansion: it is rebuilt when one changes).
pub fn load(name: &str) -> R<(Program, T)> {
    let root = std::env::var("CARGO_MANIFEST_DIR").map_err(|_| "qc/ops: CARGO_MANIFEST_DIR is not set")?;
    let (mut b, mut forms, mut texts) = (Blocks::default(), Vec::new(), Vec::new());
    for path in sources::SOURCES {
        let full = std::path::Path::new(&root).join(path);
        let src = std::fs::read(&full).map_err(|e| format!("qc/ops: {}: {e}", full.display()))?;
        let file = read_all(&mut b, &src)?;
        forms.extend_from_slice(b.items(file.payload()));
        texts.push(t().id("include_str").p("!").paren(t().lit(Literal::string(&full.display().to_string()))));
    }
    let text = t().id("concat").p("!").paren(t().commas(texts));
    let source = t().id("const").id(name).p(":").p("&").id("str").p("=").add(text).p(";");
    Ok((Program::read(b, &forms)?, source))
}


#[test]
fn primitive_contract_includes_body_and_uses() {
    fn check(src: &[u8]) -> Result<(), String> {
        let mut b = Blocks::default();
        let file = read_all(&mut b, src)?;
        let forms = b.items(file.payload()).to_vec();
        Program::read(b, &forms).map(drop)
    }

    let err = check(b"(defprim id val (id value value) 1 (fn (x y) x))").unwrap_err();
    assert!(err.contains("declares 1 arguments but its body binds 2"), "{err}");
    let err = check(b"(defprim id val (id value value) 1 (fn (x) x)) (defop (foo) (prim id dst))").unwrap_err();
    assert!(err.contains("expects 1 arguments but received 0"), "{err}");
    let err = check(b"(defprim id val id 1) (defop (foo) (prim id))").unwrap_err();
    assert!(err.contains("needs a destination"), "{err}");
    check(b"(defprim id val (id value value) 1 (fn (x) x)) (defop (foo) (prim id dst x))").unwrap();
}
