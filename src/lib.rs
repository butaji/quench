//! ql: QuenchCode + Lua. A metacircular interpreter: the Rust core holds only what would be slower
//! written in QuenchCode (values, the heap, the interpreter loop, the Lua parser, the primitives);
//! the compilers (Lua's and QuenchCode's own) are QuenchCode programs that run on the same
//! interpreter.

#![feature(explicit_tail_calls, rust_preserve_none_cc, thread_local)]
#![allow(incomplete_features)]

use std::path::Path;

/// The Lua conformance programs and their expected outputs, relative to the crate root.
pub const LUA_TESTS_DIR: &str = "tests/lua/";

pub mod asm;
#[cfg(feature = "clif")]
pub mod clif;
pub mod block;
pub mod hash;
pub mod heap;
pub mod image;
pub mod js;
pub mod kernel;
/// The standard libraries (`src/lib/`); the path attribute is needed because the crate root is `lib.rs`.
#[path = "lib/mod.rs"]
pub mod lib;
pub mod lua;
pub mod num;
pub mod op;
pub mod parallel;
pub mod pool_alloc;
pub mod proto;
pub mod qc;
pub mod value;
pub mod vm;

pub use vm::{Args, NativeFn, Vm};

/// The unit tests run on many threads at once (`pool_alloc`).
#[cfg(test)]
#[global_allocator]
static ALLOC: pool_alloc::PoolAlloc = pool_alloc::PoolAlloc;

/// The crate root: the QuenchCode sources and the Lua conformance programs live under it.
pub fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The stack of a thread that runs deep code: the specializers and compilers recurse deeply in a
/// debug build, past a thread's default stack. A stack overflow aborts the whole process, so
/// every such thread is spawned with this (`big_stack`, `on_big_stack`, the `parallel` pool).
pub const BIG_STACK: usize = 256 << 20;

/// A thread builder with the `BIG_STACK` stack.
pub fn big_stack() -> std::thread::Builder {
    std::thread::Builder::new().stack_size(BIG_STACK)
}

/// Runs `f` on a `BIG_STACK` thread and returns its result, re-raising its panic.
pub fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    big_stack().spawn(f).expect("spawn big-stack thread").join().unwrap_or_else(|e| std::panic::resume_unwind(e))
}

/// Wraps the law functions of a module (each marked `#[law]`; other items pass through): they
/// stay ordinary public functions, `LAWS` lists them for `qx laws` (qx/src/dev/laws.rs), and under
/// `cargo test` each is also a test, so a law has one body.
macro_rules! laws {
    (@collect [$($done:ident)*]) => {
        /// The module's laws by name.
        pub const LAWS: &[(&str, fn())] = &[$((stringify!($done), $done)),*];
        #[cfg(test)]
        mod as_tests {
            $(#[test] fn $done() { super::$done() })*
        }
    };
    (@collect [$($done:ident)*] $(#[doc = $d:literal])* #[law] fn $name:ident() $body:block $($rest:tt)*) => {
        $(#[doc = $d])* pub fn $name() { $crate::on_big_stack(|| $body) }
        $crate::laws!(@collect [$($done)* $name] $($rest)*);
    };
    (@collect [$($done:ident)*] $item:item $($rest:tt)*) => {
        $item
        $crate::laws!(@collect [$($done)*] $($rest)*);
    };
    ($($all:tt)*) => { $crate::laws!(@collect [] $($all)*); };
}
pub(crate) use laws;
