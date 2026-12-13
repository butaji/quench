//! A chunk's main function, and the chunks a `load` of a literal text names: static structure, compiled into the
//! caller's program before the run (`literal_chunk`).

use super::scope::FnState;
use super::{Compiler, ENV_NAME, GLOBAL_ENV_NAME, capture_scan, compile_block};
use crate::ast::{Block, CallExpr, Expr};
use crate::parser::parse_chunk;
use crate::stdlib::base_load::{LOAD_CHUNK_NAME, LOAD_GLOBAL};
use quench_runtime::bytecode::{Emit as _, FunctionDraft, ResidualProgram};

impl Compiler {
    /// Compiles `block` as a chunk's main function, whose `_ENV` is the realm's global table: its id and draft.
    pub(super) fn compile_main(&mut self, block: &Block) -> Result<(u32, FunctionDraft), String> {
        let scan = capture_scan::scan_block(block);
        let id = self.prog.reserve_function();
        let rest = scan.reads_varargs;
        let mut main_fn = FnState::new(id, None, u16::from(rest), rest, scan);
        let env_slot = main_fn.declare_slot_var(ENV_NAME.to_owned(), false);
        let tmp = main_fn.alloc_reg();
        let g_atom = self.prog.intern(GLOBAL_ENV_NAME);
        let g_site = self.prog.next_cache_site();
        main_fn.code.emit_load_name(tmp, g_site, g_atom);
        main_fn
            .code
            .emit_store_local(tmp, 0, 0, u32::from(env_slot));
        main_fn.next_reg = tmp;
        let caller = self.cur_fn;
        self.fn_stack.push(main_fn);
        self.cur_fn = self.fn_stack.len() - 1;
        let terminated = self.compile_block_stmts(&block.stmts);
        self.finish_body_and_return(terminated);
        let draft = match self.error.take() {
            Some(error) => Err(error),
            None => self.take_draft(None),
        };
        self.fn_stack.pop();
        self.cur_fn = caller;
        Ok((id, draft?))
    }

    /// Compiles the chunk of `call` when it is `load(text)` of one literal text that runtime `load` compiles: a
    /// function of no parent named by its text, as `literal_chunk` finds it. Its source positions are dropped: they
    /// index the text, not this program's source. Runtime `load` still compiles a program of its own, which names its
    /// chunk and positions its errors, so only a projection runs this function.
    pub(super) fn compile_literal_chunk(&mut self, call: &CallExpr) {
        let Some(text) = literal_load(call) else {
            return;
        };
        let name = self.prog.intern(text);
        if self.error.is_some() || self.literal_chunks.contains(&name) {
            return;
        }
        // A chunk that fails to compile leaves functions it reserved undefined, so its own program proves first that
        // it compiles (runtime `load` of it answers `nil` and the message, which no function stands for).
        let Ok(block) = parse_chunk(text.as_bytes()) else {
            return;
        };
        if compile_block(&block, text.as_bytes(), LOAD_CHUNK_NAME).is_err() {
            return;
        }
        self.literal_chunks.push(name);
        match self.compile_main(&block) {
            Ok((id, mut draft)) => {
                draft.name = Some(name);
                draft.source_offsets.clear();
                self.prog.define_function(id, draft);
            }
            Err(error) => self.error = Some(error),
        }
    }
}

/// The text of `load(text)`, a call of the name `load` with one literal text, UTF-8 as a name is. Whether the name
/// reads runtime `load` is the projection's fact (the callee's kind), not the syntax's.
fn literal_load(call: &CallExpr) -> Option<&str> {
    match (&*call.callee, call.args.as_slice()) {
        (Expr::Name(name, _), [Expr::Str(text, _)]) if name == LOAD_GLOBAL => {
            std::str::from_utf8(text).ok()
        }
        _ => None,
    }
}

/// The function `program` compiled for the chunk of literal text `text` (`Compiler::compile_literal_chunk`): the
/// closure runtime `load(text)` answers, its `_ENV` the realm's global table.
pub fn literal_chunk(program: &ResidualProgram, text: &str) -> Option<u32> {
    (0..program.function_count())
        .find(|&index| {
            let function = program.function(index);
            function.parent.is_none()
                && function.name.and_then(|atom| program.atoms.get(atom as usize)) == Some(text)
        })
        .map(|index| index as u32)
}
