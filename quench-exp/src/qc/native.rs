//! The QuenchCode programs the binary carries, compiled to native code: `qc_program!` turns each
//! into Rust functions, which rustc and LLVM compile with the core. `install` runs one on a VM.

/// Invokes `$m!($($extra,)* sources...)` with the Lua compiler's sources in load order, relative
/// to the crate root: loading them evaluates to `lua-compile`.
macro_rules! lua_sources {
    ($m:path $(, $extra:tt)*) => {
        $m! { $($extra,)* "qc/lua-scope.qc", "qc/lua-expr.qc", "qc/lua.qc" }
    };
}
pub(crate) use lua_sources;

/// The Lua compiler: `install` yields `lua-compile`.
pub mod lua {
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    super::lua_sources!(for_primitives, qc_program);
}

/// forms.qc, the loop and call forms' test program, compiled natively.
#[cfg(test)]
pub mod forms {
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    for_primitives!(qc_program, "src/qc/forms.qc");
}

/// The generated QuenchCode compiler (the seed, qc/gen/qc-compiler.qc): `install` yields its
/// entry, the generating extension of qc-interp.
pub mod seed {
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    for_primitives!(qc_program, "qc/gen/qc-compiler.qc");
}
