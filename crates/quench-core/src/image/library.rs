//! The library's compiled form in the boot image (`residual::seed`): the names of its definitions,
//! each one's register code (encoded words, or none), and its leaves. Written after the image's
//! tail; present exactly when the image holds a library root.

use super::{In, Out};
use crate::cost::{COST_FIELDS, Cost};
use crate::cost::residual::Entry;
use crate::residual::seed::{Coded, Library, ProgramCode};

const NO_CODE: u32 = 0;
const HAS_CODE: u32 = 1;

pub fn encode(lib: &Library, out: &mut Out) {
    out.count(lib.names.len());
    lib.names.iter().for_each(|&s| out.sym(s));
    for f in &lib.funcs {
        match f {
            None => out.word(NO_CODE),
            Some(c) => {
                out.word(HAS_CODE);
                put_code(out, c);
            }
        }
    }
    out.count(lib.leaves.len());
    for &(s, params, body) in &lib.leaves {
        out.sym(s);
        out.t(params);
        out.t(body);
    }
}

/// The library read back; `None` when it is not well formed (the image is then refused).
pub fn decode(input: &mut In) -> Option<Library> {
    let n = input.count()?;
    let names = (0..n).map(|_| input.sym()).collect::<Option<Vec<_>>>()?;
    let funcs = (0..n).map(|_| coded(input)).collect::<Option<Vec<_>>>()?;
    let leaves = (0..input.count()?).map(|_| Some((input.sym()?, input.t()?, input.t()?))).collect::<Option<Vec<_>>>()?;
    Some(Library { names, funcs, leaves })
}

fn coded(input: &mut In) -> Option<Option<Coded>> {
    match input.word()? {
        NO_CODE => Some(None),
        HAS_CODE => Some(Some(get_code(input)?)),
        _ => None,
    }
}

/// A function's code: its parameter count, variadic flag, captures, entry and register words.
fn put_code(out: &mut Out, c: &Coded) {
    out.word(c.params);
    out.word(u32::from(c.variadic));
    out.word(c.captures);
    put_entry(out, &c.entry);
    out.count(c.words.len());
    out.words(&c.words);
}

fn get_code(input: &mut In) -> Option<Coded> {
    let params = input.word()?;
    let variadic = flag(input.word()?)?;
    let captures = input.word()?;
    let entry = get_entry(input)?;
    let n = input.count()?;
    let words = (0..n).map(|_| input.word()).collect::<Option<Vec<_>>>()?;
    Some(Coded { params, variadic, captures, words, entry })
}

fn flag(w: u32) -> Option<bool> {
    match w {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The whole program's code: its functions in index order, then the entry's index.
pub fn encode_program(p: &ProgramCode, out: &mut Out) {
    out.count(p.funcs.len());
    p.funcs.iter().for_each(|c| put_code(out, c));
    out.word(p.main);
}

pub fn decode_program(input: &mut In) -> Option<ProgramCode> {
    let n = input.count()?;
    let funcs = (0..n).map(|_| get_code(input)).collect::<Option<Vec<_>>>()?;
    let main = input.word()?;
    ((main as usize) < n).then_some(ProgramCode { funcs, main })
}

/// Each count of an entry is two words: its low half, then its high half.
const HALF_BITS: u32 = 32;
/// The counts of an entry: the dearest path's, then the cheapest's.
const ENTRY_COUNTS: usize = 2 * COST_FIELDS;

fn put_entry(out: &mut Out, e: &Entry) {
    for v in e.worst.fields().into_iter().chain(e.best.fields()) {
        out.word(u32::try_from(v & u64::from(u32::MAX)).expect("a low half fits a word"));
        out.word(u32::try_from(v >> HALF_BITS).expect("a high half fits a word"));
    }
}

fn get_entry(input: &mut In) -> Option<Entry> {
    let mut counts = [0u64; ENTRY_COUNTS];
    for c in &mut counts {
        let low = u64::from(input.word()?);
        let high = u64::from(input.word()?);
        *c = low | (high << HALF_BITS);
    }
    let (worst, best) = counts.split_at(COST_FIELDS);
    let to_cost = |f: &[u64]| f.try_into().ok().map(Cost::from_fields);
    Some(Entry { worst: to_cost(worst)?, best: to_cost(best)? })
}
