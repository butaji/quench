//! The library's compiled form. The library's definitions are printed once, as register code where
//! the register printer covers them, and kept in the boot image (`image`). A program printed on a
//! machine that holds this form restores those functions at their library indices and prints only
//! the definitions that are not in it, so the library is not printed again on every run.
//!
//! Library function `i` is definition `i` of the library's residual; a function without register
//! code is absent from `funcs` and is printed with each program that needs it (its definition is
//! still in the residual the partial evaluator returns).

use super::compile::{Leaves, compile_program_seeded};
use super::exec::{Func, Native, Node, Program};
use super::regs::{self, Code};
use crate::cost::residual::Entry;
use crate::heap::Heap;
use crate::repr::word::Boxed;
use crate::term::{NodeRef, Store, Sym, T};

/// A function's register code, encoded (`regs::encode`), with its parameter count, whether it is
/// variadic, and its captures (a lifted `fn`'s).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coded {
    pub params: u32,
    pub variadic: bool,
    pub captures: u32,
    pub words: Vec<u32>,
    pub entry: Entry,
}

/// A printed program as register code: every function in index order, and the index of its entry.
/// Lifted closures keep their indices, so the whole program restores together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramCode {
    pub funcs: Vec<Coded>,
    pub main: u32,
}

/// The library's compiled form: the names of its definitions in order, the code of each (when it
/// has register code), and the leaves (small definitions printed inline at each call).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    pub names: Vec<Sym>,
    pub funcs: Vec<Option<Coded>>,
    pub leaves: Vec<(Sym, T, T)>,
}

/// The library's compiled form of `defs`, each `(define name (fn params body))`. `None` when the
/// residual does not print.
pub fn build(store: &mut Store, heap: &mut Heap, defs: &[T]) -> Option<Library> {
    let names = defs.iter().map(|&d| definition(store, d).map(|(s, _)| s)).collect::<Option<Vec<_>>>()?;
    let mut forms = defs.to_vec();
    forms.push(store.nil);
    let program = store.app("do", &forms);
    let printed = compile_program_seeded(store, heap, program, false, Leaves::Call, true, None).ok()?;
    let funcs = printed.funcs.iter().take(names.len()).map(coded).collect();
    let leaves = defs.iter().zip(&names).filter_map(|(&d, &s)| leaf(store, d).map(|(params, body)| (s, params, body))).collect();
    Some(Library { names, funcs, leaves })
}

fn coded(f: &Func) -> Option<Coded> {
    let code = f.regs.as_ref()?;
    // A lifted closure's index is not stable across runs, so a function that makes one stays printed.
    if code.ins.iter().any(|i| matches!(i, regs::Ins::Closure { .. })) {
        return None;
    }
    Some(coded_of(f, code))
}

fn coded_of(f: &Func, code: &Code) -> Coded {
    Coded { params: f.params as u32, variadic: f.variadic, captures: f.captures as u32, words: regs::encode(code), entry: f.entry }
}

/// The whole of `p` as register code, or `None` when a function has none (it then prints as before).
pub fn program_code(p: &Program) -> Option<ProgramCode> {
    let funcs = p.funcs.iter().map(|f| f.regs.as_ref().map(|code| coded_of(f, code))).collect::<Option<Vec<_>>>()?;
    Some(ProgramCode { funcs, main: p.main })
}

/// The program of a `ProgramCode`, restored into `heap`: every function at its index, with no
/// labels (labels are for profiles, which only the printed program's functions report).
pub fn restore_program(store: &Store, heap: &mut Heap, p: &ProgramCode) -> Result<Program, String> {
    let mut constants = Vec::new();
    let funcs = p.funcs.iter().map(|c| restore_one(store, heap, &mut constants, c, String::new())).collect::<Result<Vec<_>, _>>()?;
    Ok(Program { funcs, main: p.main, constants, native: Native::default() })
}

/// The name and the `fn` term of a definition.
fn definition(store: &Store, d: T) -> Option<(Sym, T)> {
    match store.items(d)? {
        &[head, name, f] if store.is(head, "define") => Some((store.as_sym(name)?, f)),
        _ => None,
    }
}

/// The `(params, body)` of `def` when it is a leaf: a small definition with fixed parameters that
/// makes no closure or continuation. Such a call is printed inline.
pub fn leaf(store: &Store, d: T) -> Option<(T, T)> {
    definition(store, d).and_then(|(_, f)| leaf_of(store, f))
}

/// The `(params, body)` of the `fn` term `f`, when it is a leaf (see `leaf`).
pub fn leaf_of(store: &Store, f: T) -> Option<(T, T)> {
    let &[_, params, body] = store.items(f)? else { return None };
    // A variadic leaf takes its arguments as a list: it is called, not inlined.
    if store.as_sym(params).is_some() {
        return None;
    }
    let mut size = 0;
    is_leaf_body(store, body, &mut size).then_some((params, body))
}

fn is_leaf_body(store: &Store, t: T, size: &mut usize) -> bool {
    *size += 1;
    if *size > LEAF_SIZE {
        return false;
    }
    match store.node(t) {
        NodeRef::List(items) => match items.first().and_then(|&h| store.as_sym(h)).map(|s| store.name(s)) {
            Some("quote") => true,
            Some("fn" | "reset" | "shift" | "define") => false,
            _ => items.iter().all(|&i| is_leaf_body(store, i, size)),
        },
        _ => true,
    }
}

/// The most term nodes a leaf definition's body may have to be printed inline.
const LEAF_SIZE: usize = 160;

/// The functions of `lib` as a program's first functions: each register-coded one restored, the
/// rest `None` (printed with the program). Its constants are roots of `constants`.
pub fn restore(store: &Store, heap: &mut Heap, constants: &mut Vec<Boxed>, lib: &Library) -> Result<Vec<Option<Func>>, String> {
    lib.funcs
        .iter()
        .zip(&lib.names)
        .map(|(code, &name)| code.as_ref().map(|c| restore_one(store, heap, constants, c, store.name(name).to_owned())).transpose())
        .collect()
}

fn restore_one(store: &Store, heap: &mut Heap, constants: &mut Vec<Boxed>, c: &Coded, label: String) -> Result<Func, String> {
    let code: Code = regs::decode(&c.words, store, heap, constants).ok_or("compiled code does not decode")?;
    let slots = code.slots;
    let params = c.params as usize;
    Ok(Func { params, variadic: c.variadic, captures: c.captures as usize, slots, body: no_body(), label, regs: Some(code), entry: c.entry })
}

/// The body of a function that runs as register code: the trampoline never calls it.
fn no_body() -> Node {
    Box::new(|_, _, _| unreachable!("register code runs in place of the body"))
}
