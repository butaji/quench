//! The bootstrap compiler: QuenchCode `Tree`s to a `Proto`, emitting op.rs instructions directly.
//! Temporary: once qc.qc (the compiler in QuenchCode) compiles itself, this only runs at build time.
//!
//! Registers are allocated as Lua's compiler does: a function's locals occupy the bottom of its
//! frame in declaration order and temporaries sit above them, released in stack order. Every
//! expression is compiled for a destination (`Dst`): a register, nowhere (effect only), or the
//! function's return (tail position, where calls become `TailCall`).

mod branch;
mod call;
mod forms;
mod goto;
mod loops;
mod notes;
mod values;
mod operators;

use crate::op::Op;
use crate::proto::{Proto, UpvalDesc};
use crate::qc::builder::Builder;
use crate::qc::heap::Heap;
use crate::tree::Tree;

pub type R<T> = Result<T, String>;

/// Where an expression's value goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dst {
    Reg(u8),
    Effect,
    Tail,
}

struct Local {
    name: String,
    reg: u8,
    captured: bool,
}

/// The function being compiled at one nesting level.
struct Func {
    b: Builder,
    locals: Vec<Local>,
    upnames: Vec<String>,
    /// The first free register: temporaries are allocated from here.
    free: u8,
    /// The loops being compiled, innermost last.
    loops: Vec<Loop>,
    /// The visible labels, and the gotos waiting for theirs.
    labels: Vec<goto::Label>,
    gotos: Vec<goto::Goto>,
}

/// A loop being compiled: where `break` lands.
struct Loop {
    /// The first register of the loop's locals: a `break` closes the captured ones from here.
    base: u8,
    breaks: Vec<usize>,
}

/// How a name resolves.
#[derive(Clone, Copy)]
enum Var {
    Local(u8),
    Upval(u8),
    Global,
}

pub struct Compiler<'h> {
    heap: &'h mut dyn Heap,
    funcs: Vec<Func>,
    /// The chunk's display name, every function's `Proto::source`.
    source: String,
    /// Whether the chunk describes a source (`notes.rs`).
    debug: bool,
}

/// Compiles a chunk: a vararg function of no parameters whose body is `forms`, returning the last.
/// `name` is also its display name, the prefix of messages from its code.
pub fn compile_chunk(heap: &mut dyn Heap, forms: &[Tree], name: &str) -> R<Proto> {
    let forms = crate::qc::expand::expand_all(forms)?;
    let debug = notes::has_lines(&forms);
    let source = if debug { name.into() } else { String::new() };
    Compiler { heap, funcs: Vec::new(), source, debug }.function(name, &[], true, &forms)
}

fn sym(t: &Tree) -> R<&str> {
    match t {
        Tree::Sym(s) => Ok(s),
        _ => Err(format!("qc: expected a name, found {t:?}")),
    }
}

fn list(t: &Tree) -> R<&[Tree]> {
    match t {
        Tree::List(items) => Ok(items),
        _ => Err(format!("qc: expected a list, found {t:?}")),
    }
}

/// The string `t` spells as a constant: `"s"`, `'s` or `'"s"`.
fn string_literal(t: &Tree) -> Option<&[u8]> {
    match t {
        Tree::Str(s) => Some(s),
        Tree::List(q) => match q.as_slice() {
            [Tree::Sym(quote), Tree::Sym(s)] if quote == "quote" => Some(s.as_bytes()),
            [Tree::Sym(quote), Tree::Str(s)] if quote == "quote" => Some(s),
            _ => None,
        },
        _ => None,
    }
}

impl Compiler<'_> {
    fn f(&mut self) -> &mut Func {
        self.funcs.last_mut().expect("a function is being compiled")
    }

    fn b(&mut self) -> &mut Builder {
        &mut self.f().b
    }

    fn emit(&mut self, op: Op, a: u8, b: u16, c: u16, d: u16) {
        self.b().emit(op, a, b, c, d);
    }

    /// Emits an instruction whose pc is patched later: a jump.
    fn emit_pc(&mut self, op: Op, a: u8, b: u16, c: u16, d: u16) -> usize {
        self.b().emit(op, a, b, c, d)
    }

    fn function(&mut self, name: &str, params: &[Tree], vararg: bool, body: &[Tree]) -> R<Proto> {
        let arity = u8::try_from(params.len()).map_err(|_| format!("qc: {name} has too many parameters"))?;
        let b = Builder::new(name, arity, vararg);
        self.funcs.push(Func { b, locals: Vec::new(), upnames: Vec::new(), free: 0, loops: Vec::new(), labels: Vec::new(), gotos: Vec::new() });
        for p in params {
            let r = self.temp()?;
            self.declare(sym(p)?, r);
        }
        self.body(body, Dst::Tail)?;
        self.check_gotos()?;
        let mut b = self.funcs.pop().expect("pushed above").b;
        b.proto.source.clone_from(&self.source);
        Ok(b.finish())
    }

    fn temp(&mut self) -> R<u8> {
        let r = self.f().free;
        self.b().reserve(r as usize + 1)?;
        self.f().free = r + 1;
        Ok(r)
    }

    fn mark(&mut self) -> u8 {
        self.f().free
    }

    fn restore(&mut self, mark: u8) {
        self.f().free = mark;
    }

    fn declare(&mut self, name: &str, reg: u8) {
        self.f().locals.push(Local { name: name.into(), reg, captured: false });
    }

    /// Leaves a scope: drops the locals declared after the first `kept`, frees their registers and
    /// closes their upvalues when a nested function captured one, unless the function returned.
    fn end_scope(&mut self, kept: usize, mark: u8, dst: Dst) {
        let nlabels = self.f().labels.len();
        self.drop_labels(nlabels, kept);
        let captured = self.f().locals.drain(kept..).any(|l| l.captured);
        if captured && dst != Dst::Tail {
            self.emit(Op::Close, mark, 0, 0, 0);
        }
        self.restore(mark);
    }

    /// Whether `name` is lexically bound anywhere, without capturing it.
    fn is_bound(&self, name: &str) -> bool {
        self.funcs.iter().any(|f| f.locals.iter().any(|l| l.name == name) || f.upnames.iter().any(|u| u == name))
    }

    fn resolve(&mut self, name: &str) -> R<Var> {
        let level = self.funcs.len() - 1;
        Ok(self.find(level, name)?.unwrap_or(Var::Global))
    }

    /// `name` at nesting `level`; a hit in an enclosing function becomes an upvalue of each level
    /// in between.
    fn find(&mut self, level: usize, name: &str) -> R<Option<Var>> {
        let inner = level + 1 < self.funcs.len();
        let f = &mut self.funcs[level];
        if let Some(l) = f.locals.iter_mut().rev().find(|l| l.name == name) {
            l.captured |= inner;
            return Ok(Some(Var::Local(l.reg)));
        }
        if let Some(i) = f.upnames.iter().position(|u| u == name) {
            return Ok(Some(Var::Upval(i as u8)));
        }
        let Some(outer) = level.checked_sub(1) else { return Ok(None) };
        let desc = match self.find(outer, name)? {
            Some(Var::Local(r)) => UpvalDesc { in_stack: true, index: r },
            Some(Var::Upval(i)) => UpvalDesc { in_stack: false, index: i },
            _ => return Ok(None),
        };
        let f = &mut self.funcs[level];
        f.upnames.push(name.into());
        Ok(Some(Var::Upval(f.b.upval(desc)?)))
    }

    fn string_const(&mut self, s: &[u8]) -> R<u16> {
        let v = self.heap.string(s);
        self.b().constant(v)
    }

    /// Compiles `e` for `dst`.
    fn expr(&mut self, e: &Tree, dst: Dst) -> R<()> {
        match e {
            Tree::List(items) => match items.split_first() {
                Some((head, args)) => self.form(head, args, dst),
                None => Err("qc: () is not an expression".into()),
            },
            _ if dst == Dst::Effect => Ok(()),
            Tree::Nil if dst == Dst::Tail => {
                self.nil(dst);
                Ok(())
            }
            Tree::Sym(name) => self.variable(name, dst),
            _ => self.value(dst, |c, r| c.atom(e, r)),
        }
    }

    /// Runs `produce`, which writes one register, for `dst`: into a temporary when the value is
    /// dropped or returned.
    fn value(&mut self, dst: Dst, produce: impl FnOnce(&mut Self, u8) -> R<()>) -> R<()> {
        match dst {
            Dst::Reg(r) => produce(self, r),
            Dst::Effect | Dst::Tail => {
                let r = self.temp()?;
                produce(self, r)?;
                if dst == Dst::Tail {
                    self.emit(Op::Return1, r, 0, 0, 0);
                }
                self.restore(r);
                Ok(())
            }
        }
    }

    /// The constant index of the datum `t`, or of `x` when `t` is `(quote x)`.
    fn literal(&mut self, t: &Tree) -> R<u16> {
        let datum = match t {
            Tree::List(q) if matches!(q.as_slice(), [Tree::Sym(quote), _] if quote == "quote") => &q[1],
            _ => t,
        };
        self.datum(datum)
    }

    fn datum(&mut self, t: &Tree) -> R<u16> {
        let v = self.heap.datum(t);
        self.b().constant(v)
    }

    /// A constant or quoted datum into `r`.
    fn atom(&mut self, t: &Tree, r: u8) -> R<()> {
        match *t {
            Tree::Int(i) if i16::try_from(i).is_ok() => self.emit(Op::LoadI, r, i as u16, 0, 0),
            Tree::Bool(b) => self.emit(Op::LoadBool, r, b as u16, 0, 0),
            Tree::Nil => self.emit(Op::LoadNil, r, 0, 0, 0),
            _ => {
                let k = self.datum(t)?;
                self.emit(Op::LoadK, r, k, 0, 0)
            }
        };
        Ok(())
    }

    fn variable(&mut self, name: &str, dst: Dst) -> R<()> {
        match (self.resolve(name)?, dst) {
            (Var::Local(r), Dst::Reg(d)) => {
                if r != d {
                    self.emit(Op::Move, d, r as u16, 0, 0);
                }
            }
            (Var::Local(r), _) => {
                self.emit(Op::Return1, r, 0, 0, 0);
            }
            (Var::Upval(i), _) => self.value(dst, |c, r| { c.emit(Op::GetUpval, r, i as u16, 0, 0); Ok(()) })?,
            (Var::Global, _) => self.value(dst, |c, r| c.global(Op::GetGlobal, r, name))?,
        }
        Ok(())
    }

    /// `GetGlobal` or `SetGlobal` of `name` with register `r`, at a fresh site.
    fn global(&mut self, op: Op, r: u8, name: &str) -> R<()> {
        let k = self.string_const(name.as_bytes())?;
        let site = self.b().site()?;
        self.emit(op, r, k, 0, site);
        Ok(())
    }

    /// `e`'s register: a local's own, or a fresh temporary holding its value.
    fn operand(&mut self, e: &Tree) -> R<u8> {
        if let Tree::Sym(name) = e
            && let Var::Local(r) = self.resolve(name)?
        {
            return Ok(r);
        }
        let r = self.temp()?;
        self.expr(e, Dst::Reg(r))?;
        Ok(r)
    }

    /// Nil for `dst`: the value of forms run for their effect.
    fn nil(&mut self, dst: Dst) {
        match dst {
            Dst::Reg(r) => self.emit(Op::LoadNil, r, 0, 0, 0),
            Dst::Effect => {}
            Dst::Tail => self.emit(Op::Return0, 0, 0, 0, 0),
        }
    }

    /// A sequence: every form for its effect but the last, which goes to `dst`.
    fn body(&mut self, forms: &[Tree], dst: Dst) -> R<()> {
        let Some((last, init)) = forms.split_last() else {
            self.nil(dst);
            return Ok(());
        };
        for f in init {
            self.expr(f, Dst::Effect)?;
        }
        self.expr(last, dst)
    }
}

#[cfg(test)]
mod tests;
