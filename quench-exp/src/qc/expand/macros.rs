//! `(defmacro name ((_ pattern...) template)...)`: R7RS `syntax-rules` without literals. A
//! pattern is a list of names (a name followed by `...` takes the rest of the list) and nested
//! list patterns; the first rule whose pattern matches the use rewrites it. Hygiene by renaming
//! (Clinger and Rees, "Macros That Work"): each name the template binds (in `let`, `fn`,
//! `let-values`, `for` and `forin`) that is not a pattern variable is renamed fresh at every use,
//! so a macro's own locals never capture the user's names.

use std::collections::HashMap;

use super::{Expander, R};
use crate::block::{Blocks, Head, Kind, Ref};

const ELLIPSIS: Ref = Ref::head(Head::Ellipsis);

pub struct Rule {
    pattern: Vec<Ref>,
    template: Ref,
}

/// What a pattern variable matched: one form, or the forms an ellipsis took.
#[derive(Clone)]
enum Bound {
    One(Ref),
    Many(Vec<Ref>),
}

/// Pattern variables by symbol.
type Bindings = HashMap<Ref, Bound>;

impl Expander<'_> {
    pub(super) fn defmacro(&mut self, name: Ref, rules: &[Ref]) -> R<()> {
        let bad = || format!("qc: macro {}: a rule is ((_ pattern...) template)", self.text(name));
        let mut out = Vec::new();
        for &r in rules {
            let Some(&[pattern, template]) = self.b.list(r) else { return Err(bad()) };
            let pattern = self.b.list(pattern).ok_or_else(bad)?;
            out.push(Rule { pattern: pattern.get(1..).unwrap_or_default().to_vec(), template });
        }
        self.macros.insert(name, out);
        Ok(())
    }

    /// The use `items` (head included) of macro `name` rewritten by the first matching rule.
    pub(super) fn use_macro(&mut self, name: Ref, items: &[Ref]) -> R<Ref> {
        let b: &Blocks = self.b;
        let found = self.macros[&name].iter().find_map(|r| {
            let mut bound = Bindings::new();
            matches(b, &r.pattern, &items[1..], &mut bound).then(|| (r.template, bound))
        });
        let Some((template, bound)) = found else {
            let use_ = self.list(items.iter().copied());
            return Err(format!("qc: no rule of macro {} matches {}", self.text(name), self.text(use_)));
        };
        let mut binders = Vec::new();
        introduced_binders(self.b, template, &bound, &mut binders);
        let renames: HashMap<Ref, Ref> = binders.into_iter().map(|n| (n, self.fresh(&self.text(n)))).collect();
        let hygienic = self.rename_free(template, &|s| renames.get(&s).copied());
        self.substitute(hygienic, &bound)
    }

    /// The template with each pattern variable replaced; `v ...` splices what `v` took.
    fn substitute(&mut self, t: Ref, bound: &Bindings) -> R<Ref> {
        if t.kind() == Kind::Sym {
            return match bound.get(&t) {
                Some(&Bound::One(f)) => Ok(f),
                Some(Bound::Many(_)) => Err(format!("qc: macro variable {} needs `...`", self.text(t))),
                None => Ok(t),
            };
        }
        let Some(items) = self.items(t) else { return Ok(t) };
        let mut out = Vec::new();
        let mut i = 0;
        while i < items.len() {
            match (bound.get(&items[i]), items.get(i + 1)) {
                (Some(Bound::Many(fs)), Some(&ELLIPSIS)) => {
                    out.extend_from_slice(fs);
                    i += 2;
                }
                _ => {
                    out.push(self.substitute(items[i], bound)?);
                    i += 1;
                }
            }
        }
        Ok(self.list(out))
    }
}

fn matches(b: &Blocks, pattern: &[Ref], forms: &[Ref], bound: &mut Bindings) -> bool {
    if let &[v, ELLIPSIS] = pattern
        && v.kind() == Kind::Sym
    {
        bound.insert(v, Bound::Many(forms.to_vec()));
        return true;
    }
    match (pattern.split_first(), forms.split_first()) {
        (None, None) => true,
        (Some((&p, ps)), Some((&f, fs))) => one(b, p, f, bound) && matches(b, ps, fs, bound),
        _ => false,
    }
}

fn one(b: &Blocks, p: Ref, f: Ref, bound: &mut Bindings) -> bool {
    if p == Ref::head(Head::Wildcard) {
        return true;
    }
    if p.kind() == Kind::Sym {
        bound.insert(p, Bound::One(f));
        return true;
    }
    match (b.list(p), b.list(f)) {
        (Some(ps), Some(fs)) => matches(b, ps, fs, bound),
        _ => b.same(p, f),
    }
}

/// The names `t` binds that are not pattern variables.
fn introduced_binders(b: &Blocks, t: Ref, bound: &Bindings, out: &mut Vec<Ref>) {
    let Some(items) = b.list(t) else { return };
    let mut add = |n: Ref| {
        if n.kind() == Kind::Sym && !bound.contains_key(&n) && n != ELLIPSIS && !out.contains(&n) {
            out.push(n);
        }
    };
    let second = items.get(1).and_then(|&x| b.list(x)).unwrap_or_default();
    match items.first().and_then(|&h| Head::of(h)) {
        Some(Head::Let) => second.iter().filter_map(|&x| b.list(x)?.first().copied()).for_each(&mut add),
        Some(Head::Fn | Head::ForIn) => second.iter().copied().for_each(&mut add),
        Some(Head::For) => second.first().copied().into_iter().for_each(&mut add),
        Some(Head::LetValues) => second.first().and_then(|&ns| b.list(ns)).unwrap_or_default().iter().copied().for_each(&mut add),
        _ => {}
    }
    items.iter().for_each(|&i| introduced_binders(b, i, bound, out));
}
