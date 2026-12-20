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
/// The ops' files, in the order their forms are read: the one list the native printer and `qx gen`
/// (`src/qc/rust_ops.rs`, which includes it by path) read them by.
#[path = "sources.rs"]
pub mod sources;
pub mod native;

use ql::block::Blocks;
use crate::dev::codegen::emit::R;
use ql::qc::reader::read_all;
use crate::dev::codegen::tokens::{T, t};

pub use ql::clif::model::{Kind, Program};

/// The typed payload decode of a coded call, as the native printer writes it.
fn decode(o: &T, ty: T) -> T {
    t().p("<").add(ty).id("as").path(&["crate", "vm", "wire", "Decode"]).p(">").p("::").id("decode").paren(t().id("c").p(",").p("&").add(o.clone()))
}

/// The ops program: the op files (`sources::SOURCES`) read and checked.
pub fn load() -> R<Program> {
    let (mut b, mut forms) = (Blocks::default(), Vec::new());
    for path in sources::SOURCES {
        let src = std::fs::read(crate::dev::codegen::source_path(path)).map_err(|e| format!("qc/ops: {path}: {e}"))?;
        let file = read_all(&mut b, &src)?;
        forms.extend_from_slice(b.items(file.payload()));
    }
    Program::read(b, &forms)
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
