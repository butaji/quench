//! The QuenchCode programs the binary carries, compiled to native code: `qc_program!` turns each
//! into Rust functions, which rustc and LLVM compile with the core. `install` runs one on a VM.

/// `const $name: &str`: the sources named, concatenated in order.
macro_rules! source_text {
    ($name:ident, $($path:literal),*) => {
        pub const $name: &str = concat!($(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path))),*);
    };
}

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

/// Invokes `$m!($($extra,)* source)` with the generated Lua compiler's source (cogen of lua-interp,
/// qc/gen/lua-compiler.qc), relative to the crate root.
macro_rules! lua_gen_source {
    ($m:path $(, $extra:tt)*) => {
        $m! { $($extra,)* "qc/gen/lua-compiler.qc" }
    };
}
pub(crate) use lua_gen_source;

// The generated Lua compiler's text: the program the `luagen` module compiles natively, and the text
// a startup compares a disk copy against.
lua_gen_source!(source_text, GEN_TEXT);

/// `const $name: &str`: the path named, relative to the crate root.
macro_rules! source_path {
    ($name:ident, $path:literal) => {
        pub const $name: &str = $path;
    };
}

// The generated Lua compiler's path under the crate root, as a disk session reads it.
lua_gen_source!(source_path, GEN_PATH);

/// The generated Lua compiler, natively compiled: `install` yields its entry, the generating
/// function of Lua chunks.
pub mod luagen {
    const SLOT: usize = super::Program::LuaGen as usize;
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    super::lua_gen_source!(for_primitives, qc_program);
}

/// The Lua parser, natively compiled: `install` yields its entry, `lua-parse` (the source and its
/// chunk name to the tree).
pub mod luaparse {
    const SLOT: usize = super::Program::LuaParse as usize;
    use qc_macro::qc_program;
    qc_program! {
        "qc/parse.qc", "qc/lua-grammar.qc" ;
        "fail" qc::primitives::fail,
        "str-byte" lib::prim::string::byte,
        "str-sub" lib::prim::string::sub,
        "str-len" lib::prim::string::len,
        "str-span" lib::prim::string::span,
        "str-cspan" lib::prim::string::cspan,
        "tree-node" lib::prim::base::tree_node,
        "str-char" lib::prim::string::char,
        "to-str" lib::prim::string::to_str,
        "to-number" lib::prim::base::to_number,
        "integer?" lib::prim::num::is_integer,
    }
}

/// qc-emit.qc, the QuenchCode compiler: `install` yields `qe-compile`, the entry that takes a
/// chunk's expanded forms to its prototype's handle.
pub mod emit {
    const SLOT: usize = super::Program::Emit as usize;
    use crate::qc::primitives::for_primitives;
    use qc_macro::qc_program;
    for_primitives!(qc_program, "qc/qc-emit.qc");
}

/// Invokes `$m!($($extra,)* sources...)` with the standard library's sources in load order,
/// relative to the crate root: its primitives' declarations first.
#[macro_export]
macro_rules! stdlib_sources {
    ($m:path $(, $extra:tt)*) => {
        $m! { $($extra,)* "qc/lib/prims.qc", "qc/lib/args.qc", "qc/lib/math.qc", "qc/lib/base.qc", "qc/lib/table.qc", "qc/lib/string.qc", "qc/lib/sort.qc" }
    };
}
pub(crate) use stdlib_sources;

/// `const $name: &[&str]`: the sources named, relative to the crate root.
macro_rules! source_paths {
    ($name:ident, $($path:literal),*) => {
        pub const $name: &[&str] = &[$($path),*];
    };
}

/// `const $name: &[(&str, &str)]`: each source named, with its text, in order.
macro_rules! source_files {
    ($name:ident, $($path:literal),*) => {
        pub const $name: &[(&str, &str)] = &[$(($path, include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path)))),*];
    };
}

// The standard library's sources, and the text each file was compiled from.
stdlib_sources!(source_paths, STDLIB_PATHS);
stdlib_sources!(source_files, STDLIB_FILES);

/// The Lua standard library: QuenchCode over the primitives `qc/lib/prims.qc` declares, whose
/// natives `install` registers into the globals.
pub mod stdlib {
    const SLOT: usize = super::Program::Stdlib as usize;
    use qc_macro::qc_program;
    super::stdlib_sources!(qc_program);

    /// Registers the library's natives and runs its top-level forms: the native library, or
    /// the bytecode of the sources a dev session adopted from disk (`disk`).
    pub fn open(vm: &mut crate::vm::Vm) {
        if let Some(files) = crate::qc::disk::stdlib() {
            let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
            return crate::qc::library::open(vm, &files).unwrap_or_else(|e| panic!("qc/lib: {e}"));
        }
        crate::lib::register(vm, NATIVES);
        install_fresh(vm).expect("the standard library installs");
    }
}

// Keep the native compiler, emitter and projection tests on identical guest inputs.
macro_rules! guest_programs {
    ($($name:ident => ($slot:ident, $path:tt)),+ $(,)?) => {
        pub(crate) const GUEST_PROGRAMS: &[(&str, &str)] = &[
            $((stringify!($name), include_str!(concat!("../../", $path)))),+
        ];
        $(
            #[cfg(test)]
            pub mod $name {
                pub const SOURCE: &[u8] = include_bytes!(concat!("../../", $path));
                const SLOT: usize = super::Program::$slot as usize;
                use crate::qc::primitives::for_primitives;
                use qc_macro::qc_program;
                for_primitives!(qc_program, $path);
            }
        )+
    };
}

guest_programs! {
    forms => (Forms, "tests/data/qc/forms.qc"),
    values => (Values, "tests/data/qc/values.qc"),
}
