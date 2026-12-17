//! The library's compiled form in the boot image (`residual::seed`): the names of its definitions,
//! each one's register code (encoded words, or none), and its leaves. Written after the image's
//! tail; present exactly when the image holds a library root.

use super::{In, Out};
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
            let n = input.count()?;
            let words = (0..n).map(|_| input.word()).collect::<Option<Vec<_>>>()?;
            Some(Some(Coded { params, words }))
        }
        _ => None,
    }
}
