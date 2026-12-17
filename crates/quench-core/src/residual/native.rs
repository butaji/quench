//! Native printing of residual functions (Cranelift JIT). Every definition that `select` admits
//! (and every lifted closure) is turned into an owned IR when the program is printed (`ir`); its
//! printed closure body stays in place as the fallback. Its machine code is made only when the
//! body gets hot (`lazy`, `jit`): then its entry is what the closure world calls. Native bodies
//! call each other through a table of entries; rows are called through the row helper (`helpers`).

mod arith;
mod emit;
mod entry;
mod helpers;
mod ir;
mod jit;
mod lazy;
pub mod select;
mod tags;
mod words;
#[cfg(test)]
mod tests;

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::heap::Heap;
use crate::repr::word::Boxed;
use crate::residual::compile::Lifted;
use crate::residual::exec::Func;
use crate::term::{Store, Sym, T};
use ir::Calls;
use jit::Hub;
use lazy::{Lazy, wire};
use rustc_hash::FxHashMap;
use select::Candidate;
use words::Words;

/// Attaches the native printing to the printed functions. `defs` are the residual's `(define name
/// (fn params body))` terms, `index` the function index of each name, `lifted` the printed closures.
/// Atom words made for the code are pushed to `roots`. Returns the compiled-code owner (kept alive
/// with the program) and the count of bodies compiled so far.
pub fn attach(store: &Store, defs: &[T], index: &FxHashMap<Sym, u32>, funcs: &mut [Option<Func>], heap: &mut Heap, roots: &mut Vec<Boxed>, lifted: &[Lifted]) -> Result<(Box<dyn Any>, Rc<Cell<usize>>), String> {
    let (cands, slots) = candidates(store, defs, index, lifted)?;
    let defined: Vec<Sym> = cands.iter().filter_map(|c| c.name).collect();
    let chosen: Vec<usize> = select::select(store, &cands, &defined);
    let compiled = Rc::new(Cell::new(0));
    let hub = Rc::new(RefCell::new(Hub::new(chosen.len(), compiled.clone())));
    let calls = Calls::new(&cands, &chosen, &defined);
    for (slot, &i) in chosen.iter().enumerate() {
        let c = &cands[i];
        let body = ir::body(Words { store, heap: &mut *heap, roots: &mut *roots }, &calls, c.name, &c.params, c.body);
        wire(&mut funcs[slots[i] as usize], Lazy::new(slot, body, hub.clone()));
    }
    Ok((Box::new(hub), compiled))
}

/// The candidates (named definitions, then lifted closures), and the function index each prints to.
fn candidates(store: &Store, defs: &[T], index: &FxHashMap<Sym, u32>, lifted: &[Lifted]) -> Result<(Vec<Candidate>, Vec<u32>), String> {
    let mut cands = Vec::with_capacity(defs.len() + lifted.len());
    let mut slots = Vec::with_capacity(defs.len() + lifted.len());
    for &d in defs {
        let Some(c) = definition(store, d)? else { continue };
        let name = c.name.ok_or("definition name")?;
        slots.push(*index.get(&name).ok_or("definition index")?);
        cands.push(c);
    }
    for l in lifted {
        cands.push(Candidate { name: None, params: l.params.iter().chain(&l.captured).copied().collect(), body: l.body });
        slots.push(l.index);
    }
    Ok((cands, slots))
}

/// The candidate of a residual definition `(define name (fn params body))`; none for a variadic one,
/// which takes its arguments as a list and prints as closures only.
fn definition(store: &Store, d: T) -> Result<Option<Candidate>, String> {
    let [_, name, f] = store.items(d).ok_or("not a definition")? else { return Err("not a definition".into()) };
    let name = store.as_sym(*name).ok_or("definition name")?;
    let [_, params, body] = store.items(*f).ok_or("definition is not a fn")? else { return Err("definition is not a fn".into()) };
    let Some(items) = store.items(*params) else { return Ok(None) };
    let params = items.iter().map(|&p| store.as_sym(p).ok_or("fn param")).collect::<Result<_, _>>()?;
    Ok(Some(Candidate { name: Some(name), params, body: *body }))
}
