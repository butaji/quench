//! The tooling lane behind the `qx` binary: the kernel's programs loaded from disk at run time, so a
//! `.qc` or `.lua` program file needs no rustc.

pub mod jstree;
pub mod kernel;
pub mod laws;
pub mod lpt;
pub mod lua_kernel;
pub mod oracle;
pub mod parse;
pub mod rss;
pub mod source;

/// The crate root: the QuenchCode sources and the conformance programs live under it.
pub fn root() -> &'static std::path::Path {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
}
