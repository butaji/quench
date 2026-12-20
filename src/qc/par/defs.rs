//! The definitions a VM loaded: each global's defining form as read, and which compiler took it,
//! so a worker VM loads the same code. Indexed by symbol id: a name's definition is one load.

use crate::block::{Blocks, Kind, Ref};

/// No definition of the symbol.
const NONE: u32 = u32::MAX;
/// The flag of a definition the QuenchCode compiler (the seed) took, above its form's index;
/// without it the QuenchCode emitter took it.
const SEEDED: u32 = 1 << (u32::BITS - 1);

/// The top-level definitions loaded, in load order, and each symbol's last.
#[derive(Clone)]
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

impl Default for Defs {
    fn default() -> Defs {
        Defs::new()
    }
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

    /// The definition of `s` with every definition it reads, transitively, in load order; and the
    /// names those read that no definition loaded makes (a primitive, a local, or a global the
    /// host set).
    pub fn closure(&self, b: &Blocks, s: u32) -> (Vec<Def>, Vec<u32>) {
        let mut seen = vec![false; b.syms.len()];
        let (mut wanted, mut out, mut free) = (vec![s], Vec::new(), Vec::new());
        while let Some(s) = wanted.pop() {
            if std::mem::replace(&mut seen[s as usize], true) {
                continue;
            }
            match self.of(s) {
                Some(d) => {
                    out.push(d);
                    reads(b, self.form(d), &mut wanted);
                }
                None => free.push(s),
            }
        }
        out.sort();
        (out, free)
    }
}

/// The names `r` reads: its symbols, and its strings, quoted or not, for a string names the
/// global `global-get` reads by it (an algebra's record names its functions so).
fn reads(b: &Blocks, r: Ref, out: &mut Vec<u32>) {
    match r.kind() {
        Kind::Sym | Kind::Str => out.push(r.payload()),
        Kind::Node => b.list(r).unwrap_or_default().iter().for_each(|&x| reads(b, x, out)),
        _ => {}
    }
}
