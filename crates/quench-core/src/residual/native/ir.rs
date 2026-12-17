//! The owned IR of an admitted body: its words, variables and calls, with no term and no symbol in
//! it. It is built when the program is printed (cheap: no machine code), and the body is compiled
//! from it only once it gets hot (`jit`). Quoted atoms are made here, rooted as the printer roots
//! them; rows are kept by their word's address, which is static.

use rustc_hash::{FxHashMap, FxHashSet};

use super::arith::{BINARY_ARITY, Binary};

/// The operands of the unary predicates (`int?`, `list?`).
const UNARY_ARITY: usize = 1;
use super::select::Candidate;
use super::words::{Words, false_bits};
use crate::kernel;
use crate::term::{NodeRef, Store, Sym, T};

/// A body ready for emission: `arity` parameters (variables `0..arity`), `vars` variables in all,
/// the nil and false words its truth tests compare with, and its root expression.
pub struct Body {
    pub arity: usize,
    pub vars: usize,
    pub nil: u64,
    pub falsy: u64,
    pub root: Ir,
}

pub enum Ir {
    /// A word: a quoted atom, or a constant.
    Word(u64),
    Var(u32),
    If(Box<Ir>, Box<Ir>, Box<Ir>),
    /// Each variable's initializer, in order, then the body.
    Let(Vec<(u32, Ir)>, Box<Ir>),
    /// A self tail call: the new arguments, which reassign the parameters and loop.
    Loop(Vec<Ir>),
    /// A shift, or a call of a definition that does not run natively: the call reruns as closures.
    Deopt,
    Call(Callee, Vec<Ir>),
}

pub enum Callee {
    /// A native definition: its table slot, and its arity.
    Body { slot: usize, arity: usize },
    /// A kernel row on words, with its address (the slow path of the inline rows too).
    Row(u64),
    /// A binary row with an inline path, on the row's address.
    Arith(Binary, u64),
    /// `int?` and `list?`, inline when the word's tag decides them.
    IsInt(u64),
    IsList(u64),
}

/// The definitions a body may call natively: the admitted named candidates by name (table slot
/// and arity), and every residual definition's name (a call of one that is not admitted deopts).
pub struct Calls {
    named: FxHashMap<Sym, (usize, usize)>,
    defined: FxHashSet<Sym>,
}

impl Calls {
    /// `chosen` are the admitted candidates' indices into `cands`: the table slot of each is its
    /// position in `chosen`.
    #[must_use]
    pub fn new(cands: &[Candidate], chosen: &[usize], defined: &[Sym]) -> Self {
        let named = chosen.iter().enumerate().filter_map(|(slot, &i)| cands[i].name.map(|n| (n, (slot, cands[i].params.len())))).collect();
        Self { named, defined: defined.iter().copied().collect() }
    }
}

/// Builds the body `name(params) = body` (`name` None for a lifted closure).
pub fn body(words: Words, calls: &Calls, name: Option<Sym>, params: &[Sym], body: T) -> Body {
    let nil = words.nil_bits();
    let mut b = Build { words, calls, name, arity: params.len(), env: Vec::new(), vars: 0 };
    for &p in params {
        let v = b.fresh();
        b.env.push((p, v));
    }
    let root = b.expr(body, true);
    Body { arity: params.len(), vars: b.vars as usize, nil, falsy: false_bits(), root }
}

struct Build<'a, 'c> {
    words: Words<'a>,
    calls: &'c Calls,
    name: Option<Sym>,
    arity: usize,
    env: Vec<(Sym, u32)>,
    vars: u32,
}

impl Build<'_, '_> {
    fn fresh(&mut self) -> u32 {
        self.vars += 1;
        self.vars - 1
    }

    fn lookup(&self, s: Sym) -> Option<u32> {
        self.env.iter().rev().find(|(v, _)| *v == s).map(|&(_, var)| var)
    }

    fn atom(&mut self, t: T) -> Ir {
        Ir::Word(self.words.atom(t))
    }

    /// `t` in tail position (`tail`) or for its word.
    fn expr(&mut self, t: T, tail: bool) -> Ir {
        let store = self.words.store;
        match store.node(t) {
            NodeRef::Sym(s) => match self.lookup(s) {
                Some(var) => Ir::Var(var),
                None => self.atom(t),
            },
            NodeRef::List(_) => match split_form(store, t) {
                Some((s, args)) => self.form(s, args, tail),
                None => self.atom(t),
            },
            _ => self.atom(t),
        }
    }

    fn form(&mut self, s: Sym, args: &[T], tail: bool) -> Ir {
        let store = self.words.store;
        match (store.name(s), args) {
            ("quote", [datum]) => self.atom(*datum),
            ("if", &[c, t, e]) => Ir::If(Box::new(self.expr(c, false)), Box::new(self.expr(t, tail)), Box::new(self.expr(e, tail))),
            ("let", &[bindings, body]) => {
                let depth = self.env.len();
                let binds = self.bind_all(bindings);
                let body = self.expr(body, tail);
                self.env.truncate(depth);
                Ir::Let(binds, Box::new(body))
            }
            ("reset", [body]) => self.expr(*body, tail),
            ("shift", _) => Ir::Deopt,
            _ if tail && Some(s) == self.name && args.len() == self.arity => Ir::Loop(args.iter().map(|&a| self.expr(a, false)).collect()),
            _ => self.call(s, args),
        }
    }

    /// Each `(name init)` in turn: an init sees the names bound before it.
    fn bind_all(&mut self, bindings: T) -> Vec<(u32, Ir)> {
        let store = self.words.store;
        let mut out = Vec::new();
        for &pair in store.items(bindings).unwrap_or(&[]) {
            let Some(&[name, init]) = store.items(pair) else { continue };
            let Some(s) = store.as_sym(name) else { continue };
            let v = self.expr(init, false);
            let var = self.fresh();
            out.push((var, v));
            self.env.push((s, var));
        }
        out
    }

    fn call(&mut self, s: Sym, args: &[T]) -> Ir {
        let vals: Vec<Ir> = args.iter().map(|&a| self.expr(a, false)).collect();
        if let Some(&(slot, arity)) = self.calls.named.get(&s) {
            return Ir::Call(Callee::Body { slot, arity }, vals);
        }
        let store = self.words.store;
        if self.calls.defined.contains(&s) {
            return Ir::Deopt;
        }
        let Some(word) = kernel::lookup(store, s).and_then(|p| p.word) else { return Ir::Deopt };
        let word = word as usize as u64;
        let callee = match (store.name(s), vals.len()) {
            ("int?", UNARY_ARITY) => Callee::IsInt(word),
            ("list?", UNARY_ARITY) => Callee::IsList(word),
            (name, BINARY_ARITY) => match Binary::of(name) {
                Some(op) => Callee::Arith(op, word),
                None => Callee::Row(word),
            },
            _ => Callee::Row(word),
        };
        Ir::Call(callee, vals)
    }
}

/// The head symbol and arguments of a list form, if `t` is one.
fn split_form(store: &Store, t: T) -> Option<(Sym, &[T])> {
    let NodeRef::List(items) = store.node(t) else { return None };
    let (&head, args) = items.split_first()?;
    Some((store.as_sym(head)?, args))
}
