//! The QuenchCode programs the binary carries, compiled to native code: `qc_program!` turns each
//! into Rust functions, which rustc and LLVM compile with the core. `install` runs one on a VM.

/// qc.qc, the QuenchCode compiler.
pub mod qc {
    use qc_macro::qc_program;
    crate::qc::primitives::for_primitives!(qc_program, "src/qc/qc.qc");
}
