//! A VM whose compilers come from disk: the QuenchCode compiler (the seed, `boot::SEED_PATH`, as
//! it is on disk) compiles `.qc` files, and the Lua compiler is the generated one as it is on disk
//! (`GEN_PATH`), natively compiled when that text is the one this binary carries.

use super::shown;
use ql::lua::load;
use ql::proto::Proto;
use ql::qc::boot;
use ql::value::Value;
use ql::vm::Vm;

pub use ql::qc::native::GEN_PATH;

pub use ql::root;

/// The generated Lua compiler's text as it is on disk now.
pub fn lua_source_on_disk() -> Result<String, String> {
    ql::qc::algebra::source(GEN_PATH)
}

/// Whether `file` is Lua source (anything else is QuenchCode).
pub fn is_lua(file: &str) -> bool {
    file.ends_with(".lua")
}

pub struct Session {
    pub vm: Vm,
    qc: Value,
}

impl Session {
    pub fn new() -> Result<Session, String> {
        let (vm, qc) = boot::startup()?;
        Ok(Session { vm, qc })
    }

    /// A session with the generated Lua compiler of `text` (see `load::generator_of`).
    pub fn with_lua(text: &str) -> Result<Session, String> {
        let mut s = Session::new()?;
        let qc = s.qc;
        // SAFETY: `qc` and its result were produced by this session's VM.
        let f = unsafe { load::generator_of_unchecked(&mut s.vm, qc, text) }?;
        // SAFETY: `f` is the live Lua generator returned above for this VM.
        unsafe { load::install_generator_unchecked(&mut s.vm, f) };
        Ok(s)
    }

    /// A session with the Lua compiler as it is on disk.
    pub fn with_disk_lua() -> Result<Session, String> {
        Session::with_lua(&lua_source_on_disk()?)
    }

    pub fn compile_qc(&mut self, src: &[u8], name: &str) -> Result<Proto, String> {
        ql::qc::purity::check(name, &String::from_utf8_lossy(src))?;
        // SAFETY: `self.qc` is the compiler rooted in this session's VM.
        unsafe { boot::compile_unchecked(&mut self.vm, self.qc, src, name) }
    }

    /// Check each constituent module under its own source path before concatenation.
    pub fn compile_sources(&mut self, paths: &[&str], name: &str) -> Result<Proto, String> {
        let src = ql::qc::algebra::sources(paths)?;
        // SAFETY: `self.qc` is the compiler rooted in this session's VM.
        unsafe { boot::compile_unchecked(&mut self.vm, self.qc, src.as_bytes(), name) }
    }

    pub fn compile_lua(&mut self, src: &[u8], name: &str) -> Result<Proto, String> {
        load::compile(&mut self.vm, src, name).map_err(|e| shown(&mut self.vm, e))
    }

    /// Runs QuenchCode `src`: the chunk's results.
    pub fn run_qc(&mut self, src: &[u8], name: &str) -> Result<Vec<Value>, String> {
        let proto = self.compile_qc(src, name)?;
        // SAFETY: the prototype was compiled by this session's VM.
        unsafe { boot::run_unchecked(&mut self.vm, proto) }
    }

    /// Run a QuenchCode file using this session's compiler.
    pub fn run_qc_script(&mut self, args: &[&[u8]]) -> Result<(), String> {
        // SAFETY: `qc` was produced by this session's VM in `boot::startup`.
        unsafe { boot::run_script(&mut self.vm, self.qc, args) }
    }

    /// `v` as `print` shows it.
    pub fn show(&mut self, v: Value) -> String {
        shown(&mut self.vm, v)
    }
}
