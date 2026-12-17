//! The library's compiled form in the boot image (`residual::seed`): the names of its definitions,
//! each one's register code (encoded words, or none), and its leaves. Written after the image's
//! tail; present exactly when the image holds a library root.

use super::{In, Out};
use crate::cost::{COST_FIELDS, Cost};
use crate::cost::residual::Entry;
use crate::residual::seed::{Coded, Library};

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
                out.word(c.params);
                put_entry(out, &c.entry);
                out.count(c.words.len());
                out.words(&c.words);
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
        HAS_CODE => {
            let params = input.word()?;
            let entry = get_entry(input)?;
            let n = input.count()?;
            let words = (0..n).map(|_| input.word()).collect::<Option<Vec<_>>>()?;
            Some(Some(Coded { params, words, entry }))
        }
        _ => None,
    }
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
