//! `QUENCH_DEV=qc-lower`: the Lua lowering runs in QuenchCode (`dsl/lua-lower.qc`). The Rust side
//! encodes the AST (`qc_ast`) and evaluates `lua-lower` once; a construct it does not handle makes
//! it return `unsupported`, and the caller falls back to the Rust lowering (`lower::lower_program`).

use quench_core::eval;
use quench_core::kernel::Machine;
use quench_core::pipeline::fault_message;
use quench_core::term::T;
use quench_lua_syntax::ast::Block;

use crate::qc_ast;

/// The lowered program, or `None` when `lua-lower` does not handle the program.
pub fn lower_qc(m: &mut Machine, chunk: &Block) -> Result<Option<T>, String> {
    let ast = qc_ast::block(&mut m.store, chunk);
    let quoted_ast = m.store.app("quote", &[ast]);
    let call = m.store.app("lua-lower", &[quoted_ast]);
    m.pinned.push(ast);
    let result = eval::eval(m, call);
    m.pinned.pop();
    let program = result.map_err(|f| fault_message(m, f))?;
    if m.store.is(program, "unsupported") { Ok(None) } else { Ok(Some(program)) }
}
