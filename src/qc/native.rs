//! The QuenchCode programs the binary carries, compiled to native code: `qx gen` prints each one as
//! a module of this directory (`native/NAME.rs`, from the table in `qx`'s `dev/codegen`), which rustc
//! and LLVM compile with the core. `install` runs one on a VM.

/// The natively compiled programs: each has its slot in the VM's `host.programs`, which its natives
/// read their constants from.
#[repr(usize)]
pub enum Program {
    LuaGen,
    LuaParse,
    Stdlib,
    Forms,
    Values,
    Emit,
}

/// The number of `Program`s.
pub const PROGRAMS: usize = Program::Emit as usize + 1;

/// Installs a natively compiled program on `vm` once: `build` (its generated `install_fresh`) runs
/// the first time, and every later install returns the entry that first one made.
pub(crate) fn install_once(
    vm: &mut crate::vm::Vm,
    slot: usize,
    build: fn(&mut crate::vm::Vm) -> Result<crate::value::Value, crate::value::Value>,
) -> Result<crate::value::Value, crate::value::Value> {
    if !vm.host.programs[slot].is_null() {
        return Ok(vm.host.program_entries[slot]);
    }
    match build(vm) {
        Ok(entry) => {
            vm.root_forever(entry);
            vm.host.program_entries[slot] = entry;
            Ok(entry)
        }
        Err(e) => {
            vm.host.programs[slot] = std::ptr::null();
            Err(e)
        }
    }
}

/// The generated Lua compiler's text and path: the program the `luagen` module compiles natively, and
/// the text a startup compares a disk copy against.
pub const GEN_TEXT: &str = luagen::SOURCES[0].1;
/// The generated Lua compiler's path under the crate root, as a disk session reads it.
pub const GEN_PATH: &str = luagen::SOURCES[0].0;

/// The generated programs, one module each (`qx gen`).
pub mod luagen;
pub mod luaparse;
pub mod stdlib;
pub mod emit;
#[cfg(test)]
pub mod forms;
#[cfg(test)]
pub mod values;

/// Registers the standard library's natives and runs its top-level forms: the native library, or the
/// bytecode of the sources a dev session adopted from disk (`disk`).
pub fn open_stdlib(vm: &mut crate::vm::Vm) {
    if let Some(files) = crate::qc::disk::stdlib() {
        let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
        return crate::qc::library::open(vm, &files).unwrap_or_else(|e| panic!("qc/lib: {e}"));
    }
    crate::lib::register(vm, stdlib::NATIVES);
    stdlib::install_fresh(vm).expect("the standard library installs");
}

// The guest programs the native compiler, emitter and projection tests run on identical inputs.
pub(crate) const GUEST_PROGRAMS: &[(&str, &str)] = &[("forms", include_str!("../../tests/data/qc/forms.qc")), ("values", include_str!("../../tests/data/qc/values.qc"))];
