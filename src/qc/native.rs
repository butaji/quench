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

/// A copy of program `slot`'s constants, `src` being its `K` in the VM copied: the copy's constants
/// are `rename`d, its caches and results fresh, and the copy is owned by the VM copy (`keep`), so it
/// is released with it.
pub(crate) fn duplicate_program(slot: usize, src: *const (), rename: &dyn Fn(crate::value::Value) -> crate::value::Value) -> Option<(Box<dyn std::any::Any>, *const ())> {
    fn keep<K: 'static>(copy: K) -> (Box<dyn std::any::Any>, *const ()) {
        let b = Box::new(copy);
        let p = &*b as *const K as *const ();
        (b, p)
    }
    // SAFETY: `src` is the `K` that `install_fresh` made for program `slot` in the VM being copied.
    unsafe {
        match slot {
            s if s == Program::Stdlib as usize => Some(keep((*(src as *const stdlib::K)).duplicate(rename))),
            s if s == Program::LuaGen as usize => Some(keep((*(src as *const luagen::K)).duplicate(rename))),
            s if s == Program::LuaParse as usize => Some(keep((*(src as *const luaparse::K)).duplicate(rename))),
            s if s == Program::Emit as usize => Some(keep((*(src as *const emit::K)).duplicate(rename))),
            #[cfg(test)]
            s if s == Program::Forms as usize => Some(keep((*(src as *const forms::K)).duplicate(rename))),
            #[cfg(test)]
            s if s == Program::Values as usize => Some(keep((*(src as *const values::K)).duplicate(rename))),
            _ => None,
        }
    }
}

/// The generated Lua compiler's text: the program the `luagen` module compiles natively.
pub const GEN_TEXT: &str = luagen::SOURCES[0].1;
/// The generated Lua compiler's path under the crate root.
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

/// Registers the standard library's natives and runs its top-level forms.
pub fn open_stdlib(vm: &mut crate::vm::Vm) {
    crate::lib::register(vm, stdlib::NATIVES);
    stdlib::install_fresh(vm).expect("the standard library installs");
}

// The guest programs the native compiler, emitter and projection tests run on identical inputs.
pub(crate) const GUEST_PROGRAMS: &[(&str, &str)] = &[("forms", include_str!("../../tests/data/qc/forms.qc")), ("values", include_str!("../../tests/data/qc/values.qc"))];
