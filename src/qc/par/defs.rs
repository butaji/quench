//! The definitions a VM loaded: each global's defining form as read, and which compiler took it,
//! so a worker VM loads the same code. Indexed by symbol id: a name's definition is one load.

use crate::block::{Blocks, Ref};

/// No definition of the symbol.
const NONE: u32 = u32::MAX;
/// The flag of a definition the QuenchCode compiler (the seed) took, above its form's index;
/// without it the bootstrap compiler took it.
const SEEDED: u32 = 1 << (u32::BITS - 1);

/// The top-level definitions loaded, in load order, and each symbol's last.
pub struct Defs {
    forms: Vec<Ref>,
    by_sym: Vec<u32>,
}

/// A definition: its form's index in load order, and whether the seed compiled it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Def {
    pub index: u32,
    pub seeded: bool,
}

impl Defs {
    pub const fn new() -> Defs {
        Defs { forms: Vec::new(), by_sym: Vec::new() }
    }

    /// Records the definitions among `forms` (a chunk's list of forms in `b`): each top-level
    /// `(define name ...)` or `(define (name ...) ...)` as the definition of `name`.
    pub fn record(&mut self, b: &Blocks, forms: Ref, seeded: bool) {
        for &f in b.list(forms).unwrap_or_default() {
            let Some(("define", [target, ..])) = b.form(f) else { continue };
            let name = b.list(*target).and_then(<[Ref]>::first).unwrap_or(target);
            if b.sym(*name).is_none() {
                continue;
            }
            let s = name.payload() as usize;
            if self.by_sym.len() <= s {
                self.by_sym.resize(s + 1, NONE);
            }
            self.by_sym[s] = self.forms.len() as u32 | if seeded { SEEDED } else { 0 };
            self.forms.push(f);
        }
    }

    /// Symbol `s`'s definition.
    pub fn of(&self, s: u32) -> Option<Def> {
        let e = *self.by_sym.get(s as usize).filter(|&&e| e != NONE)?;
        Some(Def { index: e & !SEEDED, seeded: e & SEEDED != 0 })
    }

    /// The symbols that have a definition.
    pub fn names(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.by_sym.len() as u32).filter(|&s| self.of(s).is_some())
    }

    pub fn form(&self, d: Def) -> Ref {
        self.forms[d.index as usize]
    }

    /// The definition of `s` with every definition it reads, transitively, in load order.
    pub fn closure(&self, b: &Blocks, s: u32) -> Vec<Def> {
        let mut seen = vec![false; b.syms.len()];
        let (mut wanted, mut out) = (vec![s], Vec::new());
        while let Some(s) = wanted.pop() {
            let Some(d) = self.of(s).filter(|_| !std::mem::replace(&mut seen[s as usize], true)) else { continue };
            out.push(d);
            reads(b, self.form(d), &mut wanted);
        }
        out.sort();
        out
    }
}

/// The symbols `r` reads outside quoted data, as symbol ids.
fn reads(b: &Blocks, r: Ref, out: &mut Vec<u32>) {
    if b.sym(r).is_some() {
        return out.push(r.payload());
    }
    if let Some(items) = b.list(r).filter(|_| b.quoted(r).is_none()) {
        items.iter().for_each(|&x| reads(b, x, out));
    }
}
