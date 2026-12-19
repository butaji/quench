//! The bootstrap compiler: QuenchCode Blocks to a `Proto`, emitting op.rs instructions directly.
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
use crate::block::{Atom, Blocks, HEAD_TEXT, Head, Ref};
use crate::qc::heap::{Heap, datum};

pub type R<T> = Result<T, String>;

/// Where an expression's value goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dst {
    Reg(u8),
    Effect,
    Tail,
}

struct Local {
    name: Ref,
    reg: u8,
    captured: bool,
    /// Another name for an enclosing local's register (`let` of a variable nothing assigns): its
    /// scope owns no register, and a capture of it is its owner's.
    alias: bool,
}

/// The function being compiled at one nesting level.
struct Func {
    b: Builder,
    locals: Vec<Local>,
    upnames: Vec<Ref>,
    /// The first free register: temporaries are allocated from here.
    free: u8,
    /// The loops being compiled, innermost last.
    loops: Vec<Loop>,
    /// The visible labels, and the gotos waiting for theirs.
    labels: Vec<goto::Label>,
    gotos: Vec<goto::Goto>,
    /// The lambda's own name, when it is the value of a name assigned once (`once.rs`).
    me: Option<Ref>,
    arity: usize,
    vararg: bool,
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
    /// The store the source was read into; quoted data are its nodes.
    src: &'h Blocks,
    funcs: Vec<Func>,
    /// The chunk's display name, every function's `Proto::source`.
    source: String,
    /// Whether the chunk describes a source (`notes.rs`).
    debug: bool,
    /// How often the chunk assigns each name (`once.rs`): once makes a lambda its name's value;
    /// never lets a `let` of a variable name the variable's register.
    bound: crate::qc::expand::once::Bound,
    /// The name the next lambda is the value of, set by a `set!` of a once-assigned name.
    pending_me: Option<Ref>,
    /// Per head: how many locals and upvalue names of the functions being compiled are that head
    /// (`enter` and `leave` keep them), so `is_bound` is a read.
    shadows: [u32; HEAD_TEXT.len()],
}

/// Compiles a chunk: a vararg function of no parameters whose body is the list `forms` of `src`
/// (expanded first, into `src`), returning the last. `name` is also its display name, the prefix
/// of messages from its code.
pub fn compile_chunk(heap: &mut dyn Heap, src: &mut Blocks, forms: Ref, name: &str) -> R<Proto> {
    let forms = expand_chunk(src, forms)?;
    compile_expanded(heap, src, forms, name)
}

/// The chunk `forms` (a list of forms in `src`) expanded: a node of the expanded forms, in `src`.
pub fn expand_chunk(src: &mut Blocks, forms: Ref) -> R<Ref> {
    let forms = src.list(forms).ok_or("qc: a chunk is a list of forms")?.to_vec();
    let forms = crate::qc::expand::expand_all(src, &forms, crate::qc::native::stdlib::PRIM_OPS);
    Ok(src.node_of(&forms))
}

/// The prototype of the chunk `forms`, a node of expanded forms (`expand_all`'s, in `src`).
pub fn compile_expanded(heap: &mut dyn Heap, src: &Blocks, forms: Ref, name: &str) -> R<Proto> {
    let forms = src.list(forms).unwrap_or_default();
    let debug = notes::has_lines(src, forms);
    let source = if debug { name.into() } else { String::new() };
    let bound = crate::qc::expand::once::bindings(src, forms);
    let shadows = [0; HEAD_TEXT.len()];
    Compiler { heap, src, funcs: Vec::new(), source, debug, bound, pending_me: None, shadows }.function(name, &[], true, forms)
}

/// The symbol `nil`: the source form of nil.
pub(super) const NIL: Ref = Ref::head(Head::Nil);

impl<'h> Compiler<'h> {
    fn sym(&self, r: Ref) -> R<&'h str> {
        self.src.sym(r).ok_or_else(|| format!("qc: expected a name, found {}", self.text(r)))
    }

    /// `r` as the name of a binding: a symbol, whose `Ref` identifies it.
    fn name(&self, r: Ref) -> R<Ref> {
        self.sym(r).map(|_| r)
    }

    fn list(&self, r: Ref) -> R<&'h [Ref]> {
        self.src.list(r).ok_or_else(|| format!("qc: expected a list, found {}", self.text(r)))
    }

    fn text(&self, r: Ref) -> String {
        let mut out = String::new();
        self.src.write(r, 0, &mut out);
        out
    }

    /// The string `r` spells as a constant: `"s"` (read as `(quote "s")`), `'s` or `'"s"`.
    fn string_literal(&self, r: Ref) -> Option<&'h [u8]> {
        match self.src.atom(self.src.quoted(r)?) {
            Atom::Sym(s) | Atom::Str(s) => Some(s),
            _ => None,
        }
    }

    /// A form headed by an unbound head: the head and the arguments.
    fn special_form(&self, r: Ref) -> Option<(Head, &'h [Ref])> {
        self.src.head_form(r).filter(|&(h, _)| !self.is_bound(h))
    }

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

    fn function(&mut self, name: &str, params: &[Ref], vararg: bool, body: &[Ref]) -> R<Proto> {
        let arity = u8::try_from(params.len()).map_err(|_| format!("qc: {name} has too many parameters"))?;
        let b = Builder::new(name, arity, vararg);
        let me = self.pending_me.take();
        self.funcs.push(Func { b, locals: Vec::new(), upnames: Vec::new(), free: 0, loops: Vec::new(), labels: Vec::new(), gotos: Vec::new(), me, arity: params.len(), vararg });
        for p in params {
            let r = self.temp()?;
            let name = self.name(*p)?;
            self.declare(name, r);
        }
        self.body(body, Dst::Tail)?;
        self.check_gotos()?;
        let f = self.funcs.pop().expect("pushed above");
        f.locals.iter().for_each(|l| self.leave(l.name));
        f.upnames.iter().for_each(|&u| self.leave(u));
        let mut b = f.b;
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

    fn declare(&mut self, name: Ref, reg: u8) {
        self.push_local(name, reg, false);
    }

    fn push_local(&mut self, name: Ref, reg: u8, alias: bool) {
        self.enter(name);
        self.f().locals.push(Local { name, reg, captured: false, alias });
    }

    /// A binding of `name` begins: a head it names is shadowed until `leave`.
    fn enter(&mut self, name: Ref) {
        if let Some(h) = Head::of(name) {
            self.shadows[h as usize] += 1;
        }
    }

    /// A binding of `name` ends.
    fn leave(&mut self, name: Ref) {
        if let Some(h) = Head::of(name) {
            self.shadows[h as usize] -= 1;
        }
    }

    /// Leaves a scope: drops the locals declared after the first `kept`, frees their registers and
    /// closes their upvalues when a nested function captured one, unless the function returned.
    fn end_scope(&mut self, kept: usize, mark: u8, dst: Dst) {
        let nlabels = self.f().labels.len();
        self.drop_labels(nlabels, kept);
        let gone: Vec<Local> = self.f().locals.drain(kept..).collect();
        gone.iter().for_each(|l| self.leave(l.name));
        for l in gone.iter().filter(|l| l.alias && l.captured) {
            if let Some(owner) = self.f().locals.iter_mut().rev().find(|o| o.reg == l.reg && !o.alias) {
                owner.captured = true;
            }
        }
        let captured = gone.iter().filter(|l| l.captured && !l.alias).map(|l| l.reg).min();
        if let Some(low) = captured
            && dst != Dst::Tail
        {
            self.emit(Op::Close, low, 0, 0, 0);
        }
        self.restore(mark);
    }

    /// Whether the head `h` is lexically bound anywhere (a local or a captured name of any
    /// function being compiled), so that a form it heads is a call.
    fn is_bound(&self, h: Head) -> bool {
        self.shadows[h as usize] > 0
    }

    fn resolve(&mut self, name: Ref) -> R<Var> {
        let level = self.funcs.len() - 1;
        Ok(self.find(level, name)?.unwrap_or(Var::Global))
    }

    /// `name` at nesting `level`; a hit in an enclosing function becomes an upvalue of each level
    /// in between.
    fn find(&mut self, level: usize, name: Ref) -> R<Option<Var>> {
        let inner = level + 1 < self.funcs.len();
        let f = &mut self.funcs[level];
        if let Some(l) = f.locals.iter_mut().rev().find(|l| l.name == name) {
            l.captured |= inner;
            return Ok(Some(Var::Local(l.reg)));
        }
        if let Some(i) = f.upnames.iter().position(|&u| u == name) {
            return Ok(Some(Var::Upval(i as u8)));
        }
        let Some(outer) = level.checked_sub(1) else { return Ok(None) };
        let desc = match self.find(outer, name)? {
            Some(Var::Local(r)) => UpvalDesc { in_stack: true, index: r },
            Some(Var::Upval(i)) => UpvalDesc { in_stack: false, index: i },
            _ => return Ok(None),
        };
        self.enter(name);
        let f = &mut self.funcs[level];
        f.upnames.push(name);
        Ok(Some(Var::Upval(f.b.upval(desc)?)))
    }

    fn string_const(&mut self, s: &[u8]) -> R<u16> {
        let v = self.heap.string(s);
        self.b().constant(v)
    }

    /// Compiles `e` for `dst`.
    fn expr(&mut self, e: Ref, dst: Dst) -> R<()> {
        match self.src.atom(e) {
            Atom::Node(n) => match self.src.items(n).split_first() {
                Some((&head, args)) => self.form(head, args, dst),
                None => Err("qc: () is not an expression".into()),
            },
            _ if dst == Dst::Effect => Ok(()),
            Atom::Sym(_) if e != NIL => self.variable(e, dst),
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
    fn literal(&mut self, t: Ref) -> R<u16> {
        self.datum(self.src.quoted(t).unwrap_or(t))
    }

    fn datum(&mut self, t: Ref) -> R<u16> {
        let v = if t == NIL { crate::value::Value::NIL } else { datum(self.heap, self.src, t) };
        self.b().constant(v)
    }

    /// A constant (the symbol `nil` among them) or quoted datum into `r`.
    fn atom(&mut self, t: Ref, r: u8) -> R<()> {
        match self.src.atom(t) {
            Atom::Int(i) if i16::try_from(i).is_ok() => self.emit(Op::LoadI, r, i as u16, 0, 0),
            Atom::Bool(b) => self.emit(Op::LoadBool, r, b as u16, 0, 0),
            Atom::Nil => self.emit(Op::LoadNil, r, 0, 0, 0),
            _ if t == NIL => self.emit(Op::LoadNil, r, 0, 0, 0),
            _ => {
                let k = self.datum(t)?;
                self.emit(Op::LoadK, r, k, 0, 0)
            }
        };
        Ok(())
    }

    fn variable(&mut self, name: Ref, dst: Dst) -> R<()> {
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
            (Var::Global, _) => self.value(dst, |c, r| c.global(Op::GetGlobal, r, c.sym(name)?))?,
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

    /// The variable `e` names: a symbol other than `nil`.
    pub(super) fn var_name(&self, e: Ref) -> Option<Ref> {
        (e != NIL && self.src.sym(e).is_some()).then_some(e)
    }

    /// `e`'s register: a local's own, or a fresh temporary holding its value.
    fn operand(&mut self, e: Ref) -> R<u8> {
        if let Some(name) = self.var_name(e)
            && let Var::Local(r) = self.resolve(name)?
        {
            return Ok(r);
        }
        let r = self.temp()?;
        self.expr(e, Dst::Reg(r))?;
        Ok(r)
    }

    /// Nil for `dst`: the value of forms run for their effect, one value as the native code's.
    fn nil(&mut self, dst: Dst) -> R<()> {
        if dst == Dst::Effect {
            return Ok(());
        }
        self.value(dst, |c, r| {
            c.emit(Op::LoadNil, r, 0, 0, 0);
            Ok(())
        })
    }

    /// A sequence: every form for its effect but the last, which goes to `dst`.
    fn body(&mut self, forms: &[Ref], dst: Dst) -> R<()> {
        let Some((&last, init)) = forms.split_last() else {
            return self.nil(dst);
        };
        for &f in init {
            self.expr(f, Dst::Effect)?;
        }
        self.expr(last, dst)
    }
}

#[cfg(test)]
mod tests;
