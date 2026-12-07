//! Lexical scoping (manual §2.6), as the parser reads the source (`lparser.c`): binds every
//! name to the local declaration that encloses it, giving each declaration a unique slot, or
//! marks it global. A function holds at most `MAX_LOCALS` active locals and captures at most
//! `MAX_UPVALUES` (5.1 `luaconf.h`); the parser raises a limit's error where it is exceeded.

use crate::ast::{CompatArg, Expr, Function, Var};

/// The name of a vararg function's implicit local (5.1 `LUA_COMPAT_VARARG`).
const COMPAT_ARG: &str = "arg";

/// `LUAI_MAXVARS`: the active locals of one function.
const MAX_LOCALS: usize = 200;
/// `LUAI_MAXUPVALUES`: the outer locals one function captures.
const MAX_UPVALUES: usize = 60;

pub struct Resolver {
    /// Visible locals, innermost last; a block's scope starts at its recorded length.
    scope: Vec<Var>,
    next_slot: u32,
    /// The enclosing functions, innermost last; the main chunk first.
    functions: Vec<Usage>,
}

/// What a function's body uses from outside its own locals.
#[derive(Default)]
struct Usage {
    /// Its first slot: every slot below it is an upvalue inside it.
    first_slot: u32,
    /// Where its locals start in the scope.
    scope_start: usize,
    /// The line of its header; 0 for the main chunk.
    line: u32,
    /// The outer slots it captures (`nups`).
    captured: Vec<u32>,
    /// Its local `arg`, when it is a vararg function other than a chunk.
    arg: Option<Var>,
    arg_referenced: bool,
    names_vararg: bool,
}

/// A limit's message (`lparser.c` `errorlimit`).
fn exceeded(function_line: u32, limit: usize, what: &str) -> String {
    let function = match function_line {
        0 => "main function".to_owned(),
        line => format!("function at line {line}"),
    };
    format!("{function} has more than {limit} {what}")
}

impl Resolver {
    /// The scope of a chunk: a vararg function without the local `arg` (`open_func`).
    pub fn chunk() -> Self {
        Resolver { scope: Vec::new(), next_slot: 0, functions: vec![Usage::default()] }
    }

    /// The number of slots declared.
    pub fn slots(&self) -> u32 {
        self.next_slot
    }

    /// Where the current block's scope starts; `close` ends it.
    pub fn mark(&self) -> usize {
        self.scope.len()
    }

    pub fn close(&mut self, mark: usize) {
        self.scope.truncate(mark);
    }

    pub fn declare(&mut self, var: &mut Var) -> Result<(), String> {
        self.room(0)?;
        var.slot = self.next_slot;
        self.next_slot += 1;
        self.scope.push(var.clone());
        Ok(())
    }

    /// Whether the innermost function has room for another local beside `pending` ones read
    /// but not yet in scope (`new_localvar`).
    pub fn room(&self, pending: usize) -> Result<(), String> {
        let usage = self.functions.last().expect("inside a function");
        if self.scope.len() - usage.scope_start + pending >= MAX_LOCALS {
            return Err(exceeded(usage.line, MAX_LOCALS, "local variables"));
        }
        Ok(())
    }

    /// Enter the body of `function`, whose header is parsed: its parameters, then its `arg`.
    pub fn open_function(&mut self, function: &mut Function) -> Result<(), String> {
        function.first_slot = self.next_slot;
        let scope_start = self.scope.len();
        self.functions.push(Usage { first_slot: function.first_slot, scope_start, line: function.lines.0, ..Usage::default() });
        for param in &mut function.params {
            self.declare(param)?;
        }
        if function.vararg {
            let mut arg = Var { name: COMPAT_ARG.into(), slot: 0 };
            self.declare(&mut arg)?;
            self.functions.last_mut().expect("pushed above").arg = Some(arg);
        }
        Ok(())
    }

    /// Leave the body of `function`, recording what it uses from outside.
    pub fn close_function(&mut self, function: &mut Function) {
        let usage = self.functions.pop().expect("opened by open_function");
        if let Some(var) = usage.arg.filter(|_| usage.arg_referenced) {
            function.compat_arg = Some(CompatArg { var, packs: !usage.names_vararg });
        }
        function.upvalues = u32::try_from(usage.captured.len()).expect("captures are bounded by slots");
        self.scope.truncate(usage.scope_start);
    }

    /// The innermost function names `...`.
    pub fn vararg(&mut self) {
        self.functions.last_mut().expect("inside a function").names_vararg = true;
    }

    /// The local `name` denotes, or the global; the reference is recorded as a capture, and
    /// as a use of some function's local `arg`.
    pub fn name(&mut self, name: String) -> Result<Expr, String> {
        let Some(var) = self.scope.iter().rev().find(|var| var.name == name).cloned() else {
            return Ok(Expr::Global(name));
        };
        self.capture(var.slot)?;
        if var.name == COMPAT_ARG {
            let owner = self.functions.iter_mut().rev().find(|u| u.arg.as_ref().is_some_and(|a| a.slot == var.slot));
            if let Some(usage) = owner {
                usage.arg_referenced = true;
            }
        }
        Ok(Expr::Local(var))
    }

    /// A reference to `slot` from the innermost function: every function between it and the
    /// slot's declaration captures the slot.
    fn capture(&mut self, slot: u32) -> Result<(), String> {
        for usage in self.functions.iter_mut().rev().take_while(|usage| usage.first_slot > slot) {
            if !usage.captured.contains(&slot) {
                usage.captured.push(slot);
                if usage.captured.len() > MAX_UPVALUES {
                    return Err(exceeded(usage.line, MAX_UPVALUES, "upvalues"));
                }
            }
        }
        Ok(())
    }
}
