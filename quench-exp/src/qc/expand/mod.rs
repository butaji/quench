//! The QuenchCode expander: the derived forms lowered to the core forms, one pass shared by the
//! bytecode compiler and the native printer, so both see one language. Nanopass-style (Keep and
//! Dybvig): each derived form is a small rewrite into the core language.
//!
//! - `(quasiquote x)` with `(unquote e)` and `(unquote-splicing e)`: data built from a template;
//! - `(match e (pattern body...)... [(else body...)])`: dispatch on a value's shape (Racket `match`
//!   restricted to list heads, literals, names and `_`);
//! - `(record name slot...)`: `(name a...)` builds one, `(name-slot r)` and `(set-name-slot! r v)`
//!   read and write its slot at a fixed index;
//! - `(defmacro name ((_ pattern...) template)...)`: syntax-rules macros, hygienic by renaming the
//!   binders a template introduces (Clinger and Rees);
//! - `(module name form...)`: the module's top-level definitions become `name/x`, so programs'
//!   globals never collide.
//!
//! - `(defnative (name params...) body...)`: a `define` whose function the native printer also
//!   exposes as a VM native (`NATIVES`);
//! - `(edge (define ...)...)`: the program's edge functions; every other function is checked
//!   to be core (`effects.rs`).
//!
//! Definitions (`defmacro`, `record`) are expansion-time facts: they leave no code behind.

pub mod effects;
mod macros;
mod matching;
mod quasi;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use crate::block::{Blocks, Head, Kind, Ref};

pub type R<T> = Result<T, String>;

/// The source form of nil.
const NIL: Ref = Ref::head(Head::Nil);

/// A record's slot accessor: its slot index (1-based, the list layout) and whether it writes.
#[derive(Clone, Copy)]
struct Slot {
    index: i64,
    write: bool,
}

/// The expander over the store the program was read into: it reads the forms there and builds
/// the expanded ones there. Macros, records and accessors are keyed by their symbol.
pub struct Expander<'b> {
    b: &'b mut Blocks,
    macros: HashMap<Ref, Vec<macros::Rule>>,
    /// Record constructors: name → slot count.
    records: HashMap<Ref, usize>,
    slots: HashMap<Ref, Slot>,
    fresh: usize,
}

/// Expands a program's top-level forms. A program that declares edge functions (`(edge ...)`)
/// is checked: its other functions must be core (`effects.rs`).
pub fn expand_all(b: &mut Blocks, forms: &[Ref]) -> R<Vec<Ref>> {
    let mut e = Expander { b, macros: HashMap::new(), records: HashMap::new(), slots: HashMap::new(), fresh: 0 };
    let forms = e.seq(forms)?;
    if !forms.iter().any(|&f| e.headed(f, Head::Edge)) {
        return Ok(forms);
    }
    Ok(effects::check(e.b, forms)?.0)
}

impl Expander<'_> {
    /// A name no program spells: `base%n`.
    fn fresh(&mut self, base: &str) -> Ref {
        self.fresh += 1;
        self.b.symbol(format!("{base}%{}", self.fresh).as_bytes())
    }

    /// The node of `items`.
    fn list(&mut self, items: impl IntoIterator<Item = Ref>) -> Ref {
        let base = self.b.base();
        items.into_iter().for_each(|r| self.b.push(r));
        self.b.close(base)
    }

    /// `(head args...)`.
    fn form(&mut self, head: Head, args: impl IntoIterator<Item = Ref>) -> Ref {
        self.list(std::iter::once(Ref::head(head)).chain(args))
    }

    fn int(&mut self, i: i64) -> Ref {
        self.b.int(i)
    }

    /// A copy of `r`'s items, when it is a list: the store grows while they are used.
    fn items(&self, r: Ref) -> Option<Vec<Ref>> {
        self.b.list(r).map(<[Ref]>::to_vec)
    }

    fn headed(&self, f: Ref, h: Head) -> bool {
        self.b.list(f).and_then(|items| items.first()) == Some(&Ref::head(h))
    }

    fn text(&self, r: Ref) -> String {
        let mut out = String::new();
        self.b.write(r, 0, &mut out);
        out
    }

    /// A sequence: definitions are recorded and dropped (nil when last), modules spliced in.
    pub fn seq(&mut self, forms: &[Ref]) -> R<Vec<Ref>> {
        let mut out = Vec::new();
        for &f in forms {
            match self.definition(f) {
                Some((Head::Defmacro, name, rest)) => self.defmacro(name, &rest)?,
                Some((Head::Record, name, rest)) => self.record(name, &rest),
                Some((Head::Module, name, rest)) => {
                    let body = self.module(name, &rest);
                    out.extend(self.seq(&body)?);
                }
                _ => out.push(self.expr(f)?),
            }
        }
        if out.is_empty() && !forms.is_empty() {
            out.push(NIL);
        }
        Ok(out)
    }

    /// `(defmacro|record|module NAME rest...)`: its head, name and rest.
    fn definition(&self, f: Ref) -> Option<(Head, Ref, Vec<Ref>)> {
        let items = self.b.list(f)?;
        let (&h, &name) = (items.first()?, items.get(1)?);
        let h = Head::of(h).filter(|h| matches!(h, Head::Defmacro | Head::Record | Head::Module))?;
        (name.kind() == Kind::Sym).then(|| (h, name, items[2..].to_vec()))
    }

    pub fn expr(&mut self, e: Ref) -> R<Ref> {
        let Some(items) = self.items(e) else { return Ok(e) };
        let Some((&h, args)) = items.split_first() else { return self.list_of(&items) };
        match (Head::of(h), args) {
            (Some(Head::Quote), _) => Ok(e),
            // A function also callable as a VM native (the native printer prints its entry).
            (Some(Head::Defnative), rest) => {
                let define = self.form(Head::Define, rest.iter().copied());
                self.expr(define)
            }
            (Some(Head::Quasiquote), &[x]) => self.quasi(x),
            (Some(Head::Match), &[subject, ref clauses @ ..]) => self.match_(subject, clauses),
            _ if self.macros.contains_key(&h) => {
                let out = self.use_macro(h, &items)?;
                self.expr(out)
            }
            _ => match self.record_use(h, args) {
                Some(lowered) => self.expr(lowered),
                None => self.list_of(&items),
            },
        }
    }

    fn list_of(&mut self, items: &[Ref]) -> R<Ref> {
        let mut out = Vec::with_capacity(items.len());
        for (i, &x) in items.iter().enumerate() {
            // Bodies may define (a nested `record` or `defmacro` is scoped like a top-level one).
            if i > 0 && matches!(self.definition(x), Some((Head::Defmacro | Head::Record, ..))) {
                out.push(NIL);
                self.seq(&[x])?;
            } else {
                out.push(self.expr(x)?);
            }
        }
        Ok(self.list(out))
    }

    fn record(&mut self, name: Ref, slots: &[Ref]) {
        self.records.insert(name, slots.len());
        let record = self.text(name);
        for (i, &s) in slots.iter().enumerate() {
            let (s, index) = (self.text(s), i as i64 + 1);
            let read = self.b.symbol(format!("{record}-{s}").as_bytes());
            let write = self.b.symbol(format!("set-{record}-{s}!").as_bytes());
            self.slots.insert(read, Slot { index, write: false });
            self.slots.insert(write, Slot { index, write: true });
        }
    }

    /// A record constructor or slot accessor applied: the list or the fixed-index access.
    fn record_use(&mut self, h: Ref, args: &[Ref]) -> Option<Ref> {
        if let Some(&n) = self.records.get(&h) {
            let mut items = args.to_vec();
            items.resize(n, NIL);
            return Some(self.form(Head::List, items));
        }
        let slot = *self.slots.get(&h)?;
        let index = self.int(slot.index);
        Some(match (slot.write, args) {
            (false, &[r]) => self.form(Head::Get, [r, index]),
            (true, &[r, v]) => self.form(Head::Put, [r, index, v]),
            _ => return None,
        })
    }

    /// A module's forms with its top-level definitions (and their uses) renamed `name/x`.
    fn module(&mut self, name: Ref, body: &[Ref]) -> Vec<Ref> {
        let module = self.text(name);
        let defined: Vec<Ref> = body.iter().filter_map(|&f| self.defined_name(f)).collect();
        let renames: HashMap<Ref, Ref> = defined.into_iter().map(|d| (d, self.b.symbol(format!("{module}/{}", self.text(d)).as_bytes()))).collect();
        body.iter().map(|&f| self.rename_free(f, &|s| renames.get(&s).copied())).collect()
    }

    fn defined_name(&self, f: Ref) -> Option<Ref> {
        let items = self.b.list(f).filter(|_| self.headed(f, Head::Define))?;
        let target = *items.get(1)?;
        let name = self.b.list(target).map_or(Some(target), |sig| sig.first().copied())?;
        (name.kind() == Kind::Sym).then_some(name)
    }

    /// `f` with each symbol `rename` maps replaced, except inside `quote`.
    fn rename_free(&mut self, f: Ref, rename: &dyn Fn(Ref) -> Option<Ref>) -> Ref {
        if f.kind() == Kind::Sym {
            return rename(f).unwrap_or(f);
        }
        match self.items(f) {
            Some(items) if !self.headed(f, Head::Quote) => {
                let out: Vec<Ref> = items.into_iter().map(|x| self.rename_free(x, rename)).collect();
                self.list(out)
            }
            _ => f,
        }
    }
}
