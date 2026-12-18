//! The tail of the boot image: the facts, the rules, the boot cells, the globals, the emitted
//! printers and the compiled forms of the library and of the partial evaluator (`image`).

use rustc_hash::FxHashMap;

use super::library;
use super::{In, NONE, Out};
use crate::kernel::Machine;
use crate::residual::seed::{Library, ProgramCode};
use crate::term::{Sym, T};

pub(super) fn encode_tail(m: &Machine, lib: Option<(T, &Library, &ProgramCode, &[u32])>, out: &mut Out) {
    m.facts.encode(out);
    out.count(m.rules.terms().count());
    m.rules.terms().for_each(|t| out.t(t));
    out.count(m.heap.len());
    for cell in &m.heap {
        out.count(cell.len());
        cell.iter().for_each(|&t| out.t(t));
    }
    out.count(m.globals.len());
    for (&s, &t) in &m.globals {
        out.sym(s);
        out.t(t);
    }
    out.count(m.emitted.len());
    for &(a, b) in &m.emitted {
        out.t(a);
        out.t(b);
    }
    if let Some((_, code, pe, words)) = lib {
        library::encode(code, out);
        library::encode_program(pe, out);
        out.count(words.len());
        out.words(words);
    }
}

/// The boot cells, the globals and the emitted printers, as the tail holds them.
pub(super) fn read_cells(input: &mut In) -> Option<(Vec<Vec<T>>, FxHashMap<Sym, T>, Vec<(T, T)>)> {
    let heap = (0..input.count()?).map(|_| input.terms()).collect::<Option<Vec<_>>>()?;
    let globals = (0..input.count()?).map(|_| Some((input.sym()?, input.t()?))).collect::<Option<FxHashMap<_, _>>>()?;
    let emitted = (0..input.count()?).map(|_| Some((input.t()?, input.t()?))).collect::<Option<Vec<_>>>()?;
    Some((heap, globals, emitted))
}

/// The library root, its compiled forms and its words: all present when the root is, none otherwise.
pub(super) fn read_library(root: u32, input: &mut In) -> Option<LibraryTail> {
    if root == NONE {
        return Some((None, None, None, None));
    }
    let code = library::decode(input)?;
    let pe = library::decode_program(input)?;
    let words = input.span()?;
    Some((Some(T(root)), Some(code), Some(pe), Some(words)))
}

/// The library section of the image: root, compiled library, compiled partial evaluator, words.
pub(super) type LibraryTail = (Option<T>, Option<Library>, Option<ProgramCode>, Option<std::ops::Range<usize>>);
