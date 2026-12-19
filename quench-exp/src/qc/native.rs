//! The QuenchCode programs the binary carries, compiled to native code: `qc_program!` turns each
//! into Rust functions, which rustc and LLVM compile with the core. `install` runs one on a VM.

/// Invokes `$m! { $($extra,)* sources... }` with the QuenchCode compiler's sources in load
/// order, relative to the crate root: loading them evaluates to `qc-compile`.
#[macro_export]
macro_rules! qc_sources {
    ($m:path $(, $extra:tt)*) => {
        $m! { $($extra,)* "src/qc/qc.qc", "src/qc/qc-ops.qc" }
    };
}
pub(crate) use qc_sources;

/// `const $name: &str`: the sources named, concatenated in order.
macro_rules! source_text {
    ($name:ident, $($path:literal),*) => {
        pub const $name: &str = concat!($(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path))),*);
    };
}

// The QuenchCode compiler's text `qc` was compiled from.
qc_sources!(source_text, QC_TEXT);

/// The natively compiled programs: each has its slot in the VM's `host.programs`, which its natives
/// read their constants from.
#[repr(usize)]
pub enum Program {
    Qc,
    Lua,
    Stdlib,
    Forms,
    Values,
}

/// The number of `Program`s.
pub const PROGRAMS: usize = Program::Values as usize + 1;

/// The QuenchCode compiler: `install` yields `qc-compile`.
pub mod qc {
    const SLOT: usize = super::Program::Qc as usize;
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    super::qc_sources!(for_primitives, qc_program);
}

/// Invokes `$m!($($extra,)* sources...)` with the Lua compiler's sources in load order, relative
/// to the crate root: loading them evaluates to `lua-compile`.
#[macro_export]
macro_rules! lua_sources {
    ($m:path $(, $extra:tt)*) => {
        $m! { $($extra,)* "qc/lua-scope.qc", "qc/lua-expr.qc", "qc/lua.qc" }
    };
}
pub(crate) use lua_sources;

// The Lua compiler's text `lua` was compiled from: the program it is, natively.
lua_sources!(source_text, LUA_TEXT);

/// The Lua compiler: `install` yields `lua-compile`.
pub mod lua {
    const SLOT: usize = super::Program::Lua as usize;
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    super::lua_sources!(for_primitives, qc_program);
}

/// The Lua standard library: QuenchCode over the primitives of `lib::prim`, whose natives
/// `install` registers into the globals.
pub mod stdlib {
    const SLOT: usize = super::Program::Stdlib as usize;
    use crate::lib::prim::for_prims;
    use qc_macro::qc_program;
    for_prims!(qc_program, "qc/lib/args.qc", "qc/lib/math.qc", "qc/lib/base.qc", "qc/lib/table.qc", "qc/lib/string.qc", "qc/lib/sort.qc");

    /// Registers the library's natives and runs its top-level forms.
    pub fn open(vm: &mut crate::vm::Vm) {
        crate::lib::register(vm, NATIVES);
        install(vm).expect("the standard library installs");
    }
}

/// forms.qc, the loop and call forms' test program, compiled natively.
#[cfg(test)]
pub mod forms {
    const SLOT: usize = super::Program::Forms as usize;
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    for_primitives!(qc_program, "src/qc/forms.qc");
}

/// values.qc, the multiple-value and goto forms' test program, compiled natively.
#[cfg(test)]
pub mod values {
    const SLOT: usize = super::Program::Values as usize;
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    for_primitives!(qc_program, "src/qc/values.qc");
}
