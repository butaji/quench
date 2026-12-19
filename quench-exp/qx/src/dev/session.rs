//! A VM whose compilers come from disk: the QuenchCode compiler (qc.qc, the binary's native copy)
//! compiles `.qc` files, and the Lua compiler is itself compiled from `qc/lua-*.qc` when the
//! session starts, so an edit to it takes effect on the next run.

use ql::lua::load;
use ql::proto::Proto;
use ql::qc::boot;
use ql::qc::mix::shown;
use ql::qc::{mixrt, primitives};
use ql::value::Value;
use ql::vm::Vm;

macro_rules! sources {
    ($name:ident, $($p:literal),*) => {
        /// A compiler's sources relative to the crate root, in load order: the one list `native`
        /// compiles ahead of time.
        pub const $name: &[&str] = &[$($p),*];
    };
}
ql::lua_sources!(sources, LUA_SOURCES);
ql::qc_sources!(sources, QC_SOURCES);

pub use ql::root;

/// The Lua compiler's sources as they are on disk now.
pub fn lua_sources_on_disk() -> Result<Vec<String>, String> {
    LUA_SOURCES.iter().map(|p| ql::qc::disk::read(p)).collect()
}

/// The QuenchCode compiler as qc.qc is on disk now: the native one when that is the text it was
/// compiled from, else compiled from disk by the bootstrap compiler and run as bytecode, rooted.
fn qc_compiler(vm: &mut Vm) -> Result<Value, String> {
    let text: String = QC_SOURCES.iter().map(|p| ql::qc::disk::read(p)).collect::<Result<_, _>>()?;
    if text == ql::qc::native::QC_TEXT {
        return boot::compiler(vm);
    }
    let proto = boot::bootstrap(vm, text.as_bytes(), "qc")?;
    let f = boot::run(vm, proto)?.first().copied().ok_or("qc.qc: the chunk returned no compiler")?;
    vm.registry.push(f);
    Ok(f)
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
        let mut vm = Vm::new();
        primitives::register(&mut vm);
        mixrt::register(&mut vm);
        let qc = qc_compiler(&mut vm)?;
        Ok(Session { vm, qc })
    }

    /// A session with the Lua compiler built from `sources` (see `LUA_SOURCES`).
    pub fn with_lua(sources: &[String]) -> Result<Session, String> {
        let mut s = Session::new()?;
        let compile = boot::lua_compiler(&mut s.vm, s.qc, &sources.concat())?;
        load::install_compiler(&mut s.vm, compile);
        Ok(s)
    }

    /// A session with the Lua compiler as it is on disk.
    pub fn with_disk_lua() -> Result<Session, String> {
        Session::with_lua(&lua_sources_on_disk()?)
    }

    pub fn compile_qc(&mut self, src: &[u8], name: &str) -> Result<Proto, String> {
        boot::compile(&mut self.vm, self.qc, src, name)
    }

    pub fn compile_lua(&mut self, src: &[u8], name: &str) -> Result<Proto, String> {
        load::compile(&mut self.vm, src, name).map_err(|e| shown(&mut self.vm, e))
    }

    /// Runs QuenchCode `src`: the chunk's results.
    pub fn run_qc(&mut self, src: &[u8], name: &str) -> Result<Vec<Value>, String> {
        let proto = self.compile_qc(src, name)?;
        boot::run(&mut self.vm, proto)
    }

    /// `v` as `print` shows it.
    pub fn show(&mut self, v: Value) -> String {
        shown(&mut self.vm, v)
    }
}
