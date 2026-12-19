//! The QuenchCode programs the binary carries, compiled to native code: `qc_program!` turns each
//! into Rust functions, which rustc and LLVM compile with the core. `install` runs one on a VM.

/// `const $name: &str`: the sources named, concatenated in order.
#[cfg(test)]
macro_rules! source_text {
    ($name:ident, $($path:literal),*) => {
        const $name: &str = concat!($(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path))),*);
    };
}
#[cfg(test)]
pub(crate) use source_text;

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

/// values.qc, the multiple-value and goto forms' test program, compiled natively.
#[cfg(test)]
pub mod values {
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    for_primitives!(qc_program, "src/qc/values.qc");
}

/// dsl.qc, the derived forms' test program, compiled natively.
#[cfg(test)]
pub mod dsl {
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    for_primitives!(qc_program, "src/qc/dsl.qc");
}

/// The generated QuenchCode compiler (the seed, qc/gen/qc-compiler.qc): `install` yields its
/// entry, the generating extension of qc-interp.
pub mod seed {
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    for_primitives!(qc_program, "qc/gen/qc-compiler.qc");
}
