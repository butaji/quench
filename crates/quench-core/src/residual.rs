//! Residual code on words (spec rule W1: terms are code, words are data). A residual term from
//! the partial evaluator is printed (`compile`) into a tree of Rust closures over frame slots of
//! boxed words, and run (`exec`) on the word heap: no term is built or hash-consed at run time.
//!
//! This is the base depth for residual code. Calls in tail position return to the caller's
//! trampoline, so residual loops (self tail calls) run in constant stack. `reset` delimits and
//! `shift` aborts to the nearest delimiter with its body's value, which is every use the Lua
//! lowering makes (return, break, error); a `shift` whose body uses its continuation is refused
//! at print time.

mod call;
pub mod compile;
pub mod counters;
pub mod row;
pub mod exec;
pub mod regs;
pub mod seed;
#[cfg(feature = "native")]
pub mod native;
pub mod transfer;

pub use compile::{Leaves, compile_program, compile_program_seeded, register_default};
pub use exec::{Flow, Func, Native, Program, State, run_main};
pub use transfer::transfer;

use rustc_hash::FxHashMap;

use crate::heap::Heap;
use crate::repr::word::Boxed;
use crate::term::{Store, Sym, T};

/// The native pass over the printed definitions `defs` (their `fn` terms, with their function
/// indices in `index`): admitted definitions run as machine code when `native` is set.
#[cfg(feature = "native")]
pub fn attach_native(native: bool, store: &Store, defs: &[T], index: &FxHashMap<Sym, u32>, funcs: &mut [Option<Func>], heap: &mut Heap, roots: &mut Vec<Boxed>, lifted: &[compile::Lifted]) -> Result<Native, String> {
    if !native {
        return Ok(Native::default());
    }
    let (code, count) = native::attach(store, defs, index, funcs, heap, roots, lifted)?;
    Ok(Native { count, code: Some(code) })
}

/// Without the `native` feature only the closure printer exists.
#[cfg(not(feature = "native"))]
pub fn attach_native(native: bool, _: &Store, _: &[T], _: &FxHashMap<Sym, u32>, _: &mut [Option<Func>], _: &mut Heap, _: &mut Vec<Boxed>, _: &[compile::Lifted]) -> Result<Native, String> {
    if native { Err("native printing needs the quench-core `native` feature".into()) } else { Ok(Native::default()) }
}

/// The residual's definitions `(define name (fn params body))`, in print order (index = function).
pub fn definitions(store: &Store, code: T) -> Vec<(Sym, T)> {
    let forms = match store.items(code) {
        Some([head, rest @ ..]) if store.is(*head, "do") => rest.to_vec(),
        _ => Vec::new(),
    };
    let defs = forms.split_last().map_or(&[][..], |(_, d)| d);
    defs.iter()
        .filter_map(|&d| match store.items(d) {
            Some(&[_, name, f]) => store.as_sym(name).map(|s| (s, f)),
            _ => None,
        })
        .collect()
}
