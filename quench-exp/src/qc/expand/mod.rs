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
mod unique;
mod macros;
mod matching;
mod quasi;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use crate::tree::Tree;

pub type R<T> = Result<T, String>;

/// A record's slot accessor: its slot index (1-based, the list layout) and whether it writes.
#[derive(Clone, Copy)]
struct Slot {
    index: i64,
    write: bool,
}

#[derive(Default)]
pub struct Expander {
    macros: HashMap<String, Vec<macros::Rule>>,
    /// Record constructors: name → slot count.
    records: HashMap<String, usize>,
    slots: HashMap<String, Slot>,
    fresh: usize,
}

/// `(sym args...)`.
pub fn form(head: &str, args: impl IntoIterator<Item = Tree>) -> Tree {
    Tree::List(std::iter::once(Tree::Sym(head.into())).chain(args).collect())
}

/// Expands a program's top-level forms. A program that declares edge functions (`(edge ...)`)
/// is checked: its other functions must be core (`effects.rs`).
pub fn expand_all(forms: &[Tree]) -> R<Vec<Tree>> {
    let forms = unique::lower(Expander::default().seq(forms)?);
    if !forms.iter().any(|f| matches!(head(f), Some((effects::EDGE, _)))) {
        return Ok(forms);
    }
    Ok(effects::check(forms)?.0)
}

impl Expander {
    /// A name no program spells: `base%n`.
    pub fn fresh(&mut self, base: &str) -> String {
        self.fresh += 1;
        format!("{base}%{}", self.fresh)
    }

    /// A sequence: definitions are recorded and dropped (nil when last), modules spliced in.
    pub fn seq(&mut self, forms: &[Tree]) -> R<Vec<Tree>> {
        let mut out = Vec::new();
        for f in forms {
            match head(f) {
                Some(("defmacro", [Tree::Sym(name), rules @ ..])) => self.defmacro(name, rules)?,
                Some(("record", [Tree::Sym(name), slots @ ..])) => self.record(name, slots)?,
                Some(("module", [Tree::Sym(name), body @ ..])) => out.extend(self.seq(&module(name, body))?),
                _ => out.push(self.expr(f)?),
            }
        }
        if out.is_empty() && !forms.is_empty() {
            out.push(Tree::Nil);
        }
        Ok(out)
    }

    pub fn expr(&mut self, e: &Tree) -> R<Tree> {
        let Tree::List(items) = e else { return Ok(e.clone()) };
        let Some((Tree::Sym(h), args)) = items.split_first() else { return self.list(items) };
        match (h.as_str(), args) {
            ("quote", _) => Ok(e.clone()),
            // A function also callable as a VM native (the native printer prints its entry).
            ("defnative", rest) => self.expr(&form("define", rest.iter().cloned())),
            ("quasiquote", [x]) => self.quasi(x),
            ("match", [subject, clauses @ ..]) => self.match_(subject, clauses),
            _ if self.macros.contains_key(h) => {
                let out = self.use_macro(h, items)?;
                self.expr(&out)
            }
            _ => match self.record_use(h, args) {
                Some(lowered) => self.expr(&lowered),
                None => self.list(items),
            },
        }
    }

    fn list(&mut self, items: &[Tree]) -> R<Tree> {
        let mut out = Vec::with_capacity(items.len());
        for (i, x) in items.iter().enumerate() {
            // Bodies may define (a nested `record` or `defmacro` is scoped like a top-level one).
            out.push(if i > 0 && is_definition(x) { Tree::Nil } else { self.expr(x)? });
            if i > 0 && is_definition(x) {
                self.seq(std::slice::from_ref(x))?;
            }
        }
        Ok(Tree::List(out))
    }

    fn record(&mut self, name: &str, slots: &[Tree]) -> R<()> {
        self.records.insert(name.into(), slots.len());
        for (i, s) in slots.iter().enumerate() {
            let Tree::Sym(s) = s else { return Err(format!("qc: record {name}: a slot is a name")) };
            let index = i as i64 + 1;
            self.slots.insert(format!("{name}-{s}"), Slot { index, write: false });
            self.slots.insert(format!("set-{name}-{s}!"), Slot { index, write: true });
        }
        Ok(())
    }

    /// A record constructor or slot accessor applied: the list or the fixed-index access.
    fn record_use(&self, h: &str, args: &[Tree]) -> Option<Tree> {
        if let Some(&n) = self.records.get(h) {
            let mut items = args.to_vec();
            items.resize(n, Tree::Nil);
            return Some(form("list", items));
        }
        let slot = *self.slots.get(h)?;
        Some(match (slot.write, args) {
            (false, [r]) => form("get", [r.clone(), Tree::Int(slot.index)]),
            (true, [r, v]) => form("put!", [r.clone(), Tree::Int(slot.index), v.clone()]),
            _ => return None,
        })
    }
}

/// `f`'s head symbol and arguments, when it is a list headed by a symbol.
pub fn head(f: &Tree) -> Option<(&str, &[Tree])> {
    match f {
        Tree::List(items) => match items.split_first() {
            Some((Tree::Sym(h), args)) => Some((h, args)),
            _ => None,
        },
        _ => None,
    }
}

fn is_definition(f: &Tree) -> bool {
    matches!(head(f), Some(("defmacro" | "record", [Tree::Sym(_), ..])))
}

/// A module's forms with its top-level definitions (and their uses) renamed `name/x`.
fn module(name: &str, body: &[Tree]) -> Vec<Tree> {
    let defined: Vec<&str> = body.iter().filter_map(defined_name).collect();
    let rename = |s: &str| defined.contains(&s).then(|| format!("{name}/{s}"));
    body.iter().map(|f| rename_free(f, &rename)).collect()
}

fn defined_name(f: &Tree) -> Option<&str> {
    match head(f)? {
        ("define", [Tree::Sym(n), ..]) => Some(n),
        ("define", [Tree::List(sig), ..]) => match sig.first() {
            Some(Tree::Sym(n)) => Some(n),
            _ => None,
        },
        _ => None,
    }
}

/// `f` with each symbol `rename` maps replaced, except inside `quote`.
pub fn rename_free(f: &Tree, rename: &dyn Fn(&str) -> Option<String>) -> Tree {
    match f {
        Tree::Sym(s) => rename(s).map_or_else(|| f.clone(), Tree::Sym),
        Tree::List(items) if matches!(items.first(), Some(Tree::Sym(q)) if q == "quote") => f.clone(),
        Tree::List(items) => Tree::List(items.iter().map(|x| rename_free(x, rename)).collect()),
        _ => f.clone(),
    }
}
