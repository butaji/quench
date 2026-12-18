//! Printing a residual function as register code. The forms are those `compile` prints as
//! closures, with the same meaning. A lifted `fn` is a `Closure` of the function the closure
//! printer made for it (`Lifts`), and a call of a value is a `CallValue`; a `reset` or `shift`
//! makes the whole function refuse, and it stays closures.

use rustc_hash::FxHashMap;

use super::{BinArgs, CONST_BIT, Code, Ins, Konst, Opnd, Reg};
use crate::heap::Heap;
use crate::kernel::{self, WordFn};
use crate::repr::word::Boxed;
use crate::residual::compile::free_vars;
use crate::residual::row::{Binary, binary_of, heap_row_of};
use crate::term::{NodeRef, Store, Sym, T};

type Res<X = ()> = Result<X, String>;

/// The function index of each lifted `fn` the closure printer made, by its parameters, its body
/// and the names it captures.
pub type Lifts = FxHashMap<(T, T, Vec<Sym>), u32>;

/// What the printer knows of the program: its store, the indices of its definitions, and the
/// lifted functions.
pub struct Links<'a> {
    pub store: &'a Store,
    pub defs: &'a FxHashMap<Sym, u32>,
    pub lifts: &'a Lifts,
}

/// Where an expression's value goes: a register, or the function's return.
#[derive(Clone, Copy)]
enum Sink {
    Dst(Reg),
    Tail,
}

/// The state of one function's printing.
struct Emitter<'a> {
    store: &'a Store,
    heap: &'a mut Heap,
    /// The program's constant roots: every word the code's pool holds is one of them.
    constants: &'a mut Vec<Boxed>,
    defs: &'a FxHashMap<Sym, u32>,
    lifts: &'a Lifts,
    /// The function's own index and its parameter count, for self tail calls.
    me: Option<(u32, usize)>,
    ins: Vec<Ins>,
    args: Vec<Opnd>,
    consts: Vec<Boxed>,
    sources: Vec<Konst>,
    rows: Vec<(Sym, WordFn)>,
    /// Variables in scope, innermost last: each one's slot.
    vars: Vec<(Sym, Reg)>,
    /// The next free slot, and the frame's size (one more than the highest slot used).
    top: usize,
    slots: usize,
}

/// Prints the function whose body is `body` as register code. `bound` are the names of the
/// frame's first slots (the parameters, then the captures); `me` is its index and parameter count
/// when it is a definition, whose tail calls to itself jump back. Refuses (`Err`) what it does not cover.
pub fn compile(heap: &mut Heap, constants: &mut Vec<Boxed>, links: Links, me: Option<(u32, usize)>, bound: &[Sym], body: T) -> Res<Code> {
    let vars: Vec<(Sym, Reg)> = bound.iter().enumerate().map(|(i, &s)| Ok((s, Reg::try_from(i).map_err(|_| "frame")?))).collect::<Res<_>>()?;
    let Links { store, defs, lifts } = links;
    let mut e = Emitter { store, heap, constants, defs, lifts, me, ins: Vec::new(), args: Vec::new(), consts: Vec::new(), sources: Vec::new(), rows: Vec::new(), vars, top: bound.len(), slots: bound.len() };
    e.expr(body, Sink::Tail)?;
    let konst = Reg::try_from(e.slots).ok().filter(|&k| usize::from(k) + e.consts.len() < usize::from(CONST_BIT)).ok_or("frame")?;
    for ins in &mut e.ins {
        in_frame_ins(ins, konst);
    }
    for a in &mut e.args {
        in_frame(a, konst);
    }
    let slots = usize::from(konst) + e.consts.len();
    Code { ins: e.ins.into(), args: e.args.into(), consts: e.consts.into(), sources: e.sources.into(), konst, rows: e.rows.into(), slots }.checked().ok_or("code outside its frame".into())
}

/// Moves a constant operand of the pool into its frame slot: the pool's `k` is slot `konst + k`.
fn in_frame(op: &mut Opnd, konst: Reg) {
    if *op & CONST_BIT != 0 {
        *op = konst + (*op & !CONST_BIT);
    }
}

/// `in_frame` for each operand of an instruction.
fn in_frame_ins(ins: &mut Ins, konst: Reg) {
    let f = |o: &mut Opnd| in_frame(o, konst);
    if let Some(args) = ins.bin_args_mut() {
        f(&mut args.a);
        f(&mut args.b);
        return;
    }
    match ins {
        Ins::Mov { src, .. } | Ins::Ret { src } => f(src),
        Ins::Branch { c, .. } => f(c),
        Ins::CmpBranch { a, b, .. } => {
            f(a);
            f(b);
        }
        Ins::Heap1 { a, .. } => f(a),
        Ins::Heap2 { a, b, .. } => {
            f(a);
            f(b);
        }
        Ins::Heap3 { a, b, c, .. } => {
            f(a);
            f(b);
            f(c);
        }
        Ins::CallValue { callee, .. } | Ins::TailValue { callee, .. } => f(callee),
        Ins::Row { .. } | Ins::Call { .. } | Ins::Tail { .. } | Ins::Closure { .. } | Ins::Jump { .. } => {}
        Ins::Add(_) | Ins::Sub(_) | Ins::Mul(_) | Ins::Lt(_) | Ins::Le(_) | Ins::Eq(_) => unreachable!("binary operands are handled above"),
    }
}

impl Emitter<'_> {
    fn push(&mut self, ins: Ins) -> usize {
        self.ins.push(ins);
        self.ins.len() - 1
    }

    fn here(&self) -> u32 {
        u32::try_from(self.ins.len()).unwrap_or(u32::MAX)
    }

    /// Points the jump at `at` to the instruction `to`.
    fn patch(&mut self, at: usize, to: u32) {
        match &mut self.ins[at] {
            Ins::Jump { to: t } | Ins::Branch { to: t, .. } | Ins::CmpBranch { to: t, .. } => *t = to,
            _ => {}
        }
    }

    fn alloc(&mut self) -> Res<Reg> {
        let r = Reg::try_from(self.top).ok().filter(|&r| r < CONST_BIT).ok_or("too many registers")?;
        self.top += 1;
        self.slots = self.slots.max(self.top);
        Ok(r)
    }

    /// The pool operand of constant word `v` (marked by `CONST_BIT` until `compile` moves it into
    /// the frame); a word already in the pool is shared.
    fn pool(&mut self, v: Boxed, src: Konst) -> Res<Opnd> {
        let k = match self.consts.iter().position(|&c| c == v) {
            Some(k) => k,
            None => {
                self.consts.push(v);
                self.sources.push(src);
                self.consts.len() - 1
            }
        };
        let k = Opnd::try_from(k).ok().filter(|&k| k < CONST_BIT).ok_or("constant pool")?;
        Ok(CONST_BIT | k)
    }

    /// The operand of quoted `t`: its word is made once, and kept as a root of the program.
    fn konst(&mut self, t: T) -> Res<Opnd> {
        let v = self.heap.from_term(self.store, t);
        self.constants.push(v);
        self.pool(v, Konst::Term(t))
    }

    fn slot_of(&self, s: Sym) -> Option<Reg> {
        self.vars.iter().rev().find(|&&(v, _)| v == s).map(|&(_, r)| r)
    }

    /// The index of the definition `e` names, when it is not a variable of the frame.
    fn def_of(&self, e: T) -> Option<u32> {
        let s = self.store.as_sym(e)?;
        if self.slot_of(s).is_some() {
            return None;
        }
        self.defs.get(&s).copied()
    }

    /// An operand that needs no code: a variable, a constant, a global. A definition used as a
    /// value is not one: it is a closure, made by its own instruction.
    fn simple(&mut self, e: T) -> Res<Option<Opnd>> {
        let store = self.store;
        match store.node(e) {
            NodeRef::Sym(_) if self.def_of(e).is_some() => Ok(None),
            NodeRef::Sym(s) => self.symbol(s, e).map(Some),
            NodeRef::List(&[]) => self.konst(e).map(Some),
            NodeRef::List(&[head, x]) if store.as_sym(head).is_some_and(|s| store.name(s) == "quote") => self.konst(x).map(Some),
            NodeRef::List(_) => Ok(None),
            _ => self.konst(e).map(Some),
        }
    }

    fn symbol(&mut self, s: Sym, e: T) -> Res<Opnd> {
        if let Some(r) = self.slot_of(s) {
            return Ok(r);
        }
        let store = self.store;
        match store.name(s) {
            "true" | "false" => self.konst(e),
            other => match self.heap.global_named(other) {
                Some(v) => self.pool(v, Konst::Global(s)),
                None => Err(format!("unbound variable {other}")),
            },
        }
    }

    /// The operand of an argument: computed into a fresh register (kept until the enclosing
    /// form's instruction is emitted) unless it is simple.
    fn operand(&mut self, e: T) -> Res<Opnd> {
        if let Some(op) = self.simple(e)? {
            return Ok(op);
        }
        let r = self.alloc()?;
        self.expr(e, Sink::Dst(r))?;
        Ok(r)
    }

    /// Delivers an operand to the sink.
    fn finish(&mut self, op: Opnd, sink: Sink) {
        match sink {
            Sink::Dst(r) if op != r => {
                self.push(Ins::Mov { dst: r, src: op });
            }
            Sink::Dst(_) => {}
            Sink::Tail => {
                self.push(Ins::Ret { src: op });
            }
        }
    }

    fn expr(&mut self, e: T, sink: Sink) -> Res {
        if let Some(op) = self.simple(e)? {
            self.finish(op, sink);
            return Ok(());
        }
        let store = self.store;
        if let Some(f) = self.def_of(e) {
                return self.make_closure(f, &[], sink);
        }
        let Some(items) = store.items(e) else { return Err("not a form".into()) };
        self.form(items, sink)
    }

    fn form(&mut self, items: &[T], sink: Sink) -> Res {
        let store = self.store;
        let head = items.first().and_then(|&h| store.as_sym(h)).map(|s| store.name(s));
        match (head, items) {
            (Some("let"), &[_, bindings, body]) => self.let_form(bindings, body, sink),
            (Some("if"), &[_, c, then]) => self.if_form(c, then, None, sink),
            (Some("if"), &[_, c, then, els]) => self.if_form(c, then, Some(els), sink),
            (Some("do"), &[_, ref forms @ ..]) => self.do_form(forms, sink),
            (Some("fn"), &[_, params, body]) => self.lifted(params, body, sink),
            (Some("reset" | "shift"), _) => Err("a form without register code".into()),
            _ => self.app(items, sink),
        }
    }

    fn let_form(&mut self, bindings: T, body: T, sink: Sink) -> Res {
        let store = self.store;
        let mut pairs = store.items(bindings).ok_or("let bindings")?.to_vec();
        // `(let (... (v e)) v)` returns e, as the closure printer does.
        let last = pairs.last().and_then(|&p| store.items(p)).and_then(|p| p.first().copied());
        let returned = if last == Some(body) { pairs.pop().and_then(|p| store.items(p)?.get(1).copied()) } else { None };
        let (mark, vmark) = (self.top, self.vars.len());
        for pair in pairs {
            let &[name, init] = store.items(pair).ok_or("let binding")? else { return Err("let binding".into()) };
            let r = self.alloc()?;
            self.expr(init, Sink::Dst(r))?;
            let s = store.as_sym(name).ok_or("let name")?;
            self.vars.push((s, r));
        }
        self.expr(returned.unwrap_or(body), sink)?;
        self.vars.truncate(vmark);
        self.top = mark;
        Ok(())
    }

    fn if_form(&mut self, c: T, then: T, els: Option<T>, sink: Sink) -> Res {
        let unless = self.branch_unless(c)?;
        self.expr(then, sink)?;
        let end = match sink {
            Sink::Tail => None,
            Sink::Dst(_) => Some(self.push(Ins::Jump { to: 0 })),
        };
        let here = self.here();
        self.patch(unless, here);
        match els {
            Some(e) => self.expr(e, sink)?,
            None => {
                let nil = self.konst(self.store.nil)?;
                self.finish(nil, sink);
            }
        }
        if let Some(end) = end {
            let here = self.here();
            self.patch(end, here);
        }
        Ok(())
    }

    /// Emits a jump taken when `c` is false, returning its index to patch. A binary operation's
    /// test is fused into the jump.
    fn branch_unless(&mut self, c: T) -> Res<usize> {
        let mark = self.top;
        let at = match self.binary_app(c)? {
            Some((op, row, a, b)) => {
                let (a, b) = (self.operand(a)?, self.operand(b)?);
                self.push(Ins::CmpBranch { op, row, a, b, to: 0 })
            }
            None => {
                let c = self.operand(c)?;
                self.push(Ins::Branch { c, to: 0 })
            }
        };
        self.top = mark;
        Ok(at)
    }

    /// `(op a b)` for a binary row not shadowed by a variable or definition: its operation, row
    /// index and operand terms.
    fn binary_app(&mut self, t: T) -> Res<Option<(Binary, u16, T, T)>> {
        let store = self.store;
        let Some(items) = store.items(t) else { return Ok(None) };
        let &[head, a, b] = items else { return Ok(None) };
        let Some(s) = store.as_sym(head) else { return Ok(None) };
        let Some(op) = binary_of(store.name(s)) else { return Ok(None) };
        if self.slot_of(s).is_some() || self.defs.contains_key(&s) {
            return Ok(None);
        }
        Ok(Some((op, self.row(s)?, a, b)))
    }

    fn do_form(&mut self, forms: &[T], sink: Sink) -> Res {
        let Some((&last, init)) = forms.split_last() else {
            let nil = self.konst(self.store.nil)?;
            self.finish(nil, sink);
            return Ok(());
        };
        for &f in init {
            self.effect(f)?;
        }
        self.expr(last, sink)
    }

    /// A form whose value is discarded: computed into a scratch register when it is not simple.
    fn effect(&mut self, e: T) -> Res {
        if self.simple(e)?.is_some() || self.def_of(e).is_some() {
            return Ok(());
        }
        let mark = self.top;
        let r = self.alloc()?;
        self.expr(e, Sink::Dst(r))?;
        self.top = mark;
        Ok(())
    }

    /// `(f args...)`: a call of a definition or a row, or a call of the closure `f` computes.
    fn app(&mut self, items: &[T], sink: Sink) -> Res {
        let mark = self.top;
        match self.store.as_sym(items[0]).filter(|&s| self.slot_of(s).is_none()) {
            Some(s) => self.named_app(s, &items[1..], sink)?,
            None => self.value_app(items, sink)?,
        }
        self.top = mark;
        Ok(())
    }

    /// A call of definition or row `s`.
    fn named_app(&mut self, s: Sym, args: &[T], sink: Sink) -> Res {
        let ops = args.iter().map(|&a| self.operand(a)).collect::<Res<Vec<_>>>()?;
        match (self.defs.get(&s).copied(), sink) {
            (Some(f), Sink::Tail) if self.me == Some((f, ops.len())) => self.self_tail(&ops)?,
            (Some(f), Sink::Tail) => {
                let (at, n) = self.arg_range(&ops)?;
                self.push(Ins::Tail { func: f, at, n });
            }
            (Some(f), Sink::Dst(dst)) => {
                let (at, n) = self.arg_range(&ops)?;
                self.push(Ins::Call { func: f, at, n, dst });
            }
            (None, _) => {
                let dst = self.dst_of(sink)?;
                self.row_app(s, &ops, dst)?;
                self.finish(dst, sink);
            }
        }
        Ok(())
    }

    /// A call of the closure that `items[0]` computes (a variable or any other form). The closure
    /// is computed before the arguments, as the closure printer runs it.
    fn value_app(&mut self, items: &[T], sink: Sink) -> Res {
        let callee = self.operand(items[0])?;
        let ops = items[1..].iter().map(|&a| self.operand(a)).collect::<Res<Vec<_>>>()?;
        let (at, n) = self.arg_range(&ops)?;
        match sink {
            Sink::Tail => self.push(Ins::TailValue { callee, at, n }),
            Sink::Dst(dst) => self.push(Ins::CallValue { callee, at, n, dst }),
        };
        Ok(())
    }

    /// A lifted `fn` over the variables its body names: a closure of the function printed for it.
    fn lifted(&mut self, params: T, body: T, sink: Sink) -> Res {
        let mut captured = Vec::new();
        free_vars(self.store, body, &|s| self.slot_of(s).is_some(), &mut captured);
        let func = *self.lifts.get(&(params, body, captured.clone())).ok_or("a lifted fn not printed")?;
        let ops = captured.iter().map(|&s| self.slot_of(s).ok_or("a captured name")).collect::<Result<Vec<_>, _>>()?;
        self.make_closure(func, &ops, sink)
    }

    /// A closure of residual function `func` over the slots `captured`, into the sink.
    fn make_closure(&mut self, func: u32, captured: &[Opnd], sink: Sink) -> Res {
        let mark = self.top;
        let dst = self.dst_of(sink)?;
        let (at, n) = self.arg_range(captured)?;
        self.push(Ins::Closure { func, at, n, dst });
        self.finish(dst, sink);
        self.top = mark;
        Ok(())
    }

    /// The register a sink receives: its own, or a fresh one for the function's return.
    fn dst_of(&mut self, sink: Sink) -> Res<Reg> {
        match sink {
            Sink::Dst(r) => Ok(r),
            Sink::Tail => self.alloc(),
        }
    }

    /// Stores the arguments of a call and returns their range.
    fn arg_range(&mut self, ops: &[Opnd]) -> Res<(u32, u16)> {
        let at = u32::try_from(self.args.len()).map_err(|_| "argument table")?;
        let n = u16::try_from(ops.len()).map_err(|_| "argument count")?;
        self.args.extend_from_slice(ops);
        Ok((at, n))
    }

    /// A self tail call: the arguments are moved into the parameters in parallel. A move whose
    /// parameter no other pending move still reads is made first; a cycle (a swap, a rotation) is
    /// broken by saving one of its parameters in a fresh register. Then the body starts again.
    fn self_tail(&mut self, ops: &[Opnd]) -> Res {
        let mut pending: Vec<(Reg, Opnd)> = Vec::new();
        for (i, &op) in ops.iter().enumerate() {
            let dst = Reg::try_from(i).map_err(|_| "frame")?;
            if op != dst {
                pending.push((dst, op));
            }
        }
        while !pending.is_empty() {
            let ready = pending.iter().position(|&(dst, _)| !pending.iter().any(|&(_, src)| src == dst));
            match ready {
                Some(k) => {
                    let (dst, src) = pending.remove(k);
                    self.push(Ins::Mov { dst, src });
                }
                None => {
                    let (dst, _) = pending[0];
                    let saved = self.alloc()?;
                    self.push(Ins::Mov { dst: saved, src: dst });
                    for (_, src) in &mut pending {
                        if *src == dst {
                            *src = saved;
                        }
                    }
                }
            }
        }
        self.push(Ins::Jump { to: 0 });
        Ok(())
    }

    fn row_app(&mut self, s: Sym, ops: &[Opnd], dst: Reg) -> Res {
        if let Some(row) = heap_row_of(self.store.name(s), ops.len()) {
            let ins = match *ops {
                [a] => Ins::Heap1 { row, dst, a },
                [a, b] => Ins::Heap2 { row, dst, a, b },
                [a, b, c] => Ins::Heap3 { row, dst, a, b, c },
                _ => return Err("heap row arity".into()),
            };
            self.push(ins);
            return Ok(());
        }
        let row = self.row(s)?;
        match (binary_of(self.store.name(s)), ops) {
            (Some(op), &[a, b]) => {
                self.push(Ins::bin(op, BinArgs { row, dst, a, b }));
            }
            _ => {
                let (at, n) = self.arg_range(ops)?;
                self.push(Ins::Row { row, at, n, dst });
            }
        }
        Ok(())
    }

    /// The index of row `s` in the code's row table, added on first use.
    fn row(&mut self, s: Sym) -> Res<u16> {
        if let Some(i) = self.rows.iter().position(|&(v, _)| v == s) {
            return u16::try_from(i).map_err(|_| "row table".into());
        }
        let store = self.store;
        let word = kernel::lookup(store, s).and_then(|p| p.word).ok_or_else(|| format!("no word row for {}", store.name(s)))?;
        self.rows.push((s, word));
        u16::try_from(self.rows.len() - 1).map_err(|_| "row table".into())
    }
}
