//! `(defmacro name ((_ pattern...) template)...)`: R7RS `syntax-rules` without literals. A
//! pattern is a list of names (a name followed by `...` takes the rest of the list) and nested
//! list patterns; the first rule whose pattern matches the use rewrites it. Hygiene by renaming
//! (Clinger and Rees, "Macros That Work"): each name the template binds (in `let`, `fn`,
//! `let-values`, `for` and `forin`) that is not a pattern variable is renamed fresh at every use,
//! so a macro's own locals never capture the user's names.

use std::collections::HashMap;

use super::{Expander, R, rename_free};
use crate::tree::Tree;

const ELLIPSIS: &str = "...";

pub struct Rule {
    pattern: Vec<Tree>,
    template: Tree,
}

/// What a pattern variable matched: one form, or the forms an ellipsis took.
#[derive(Clone)]
enum Bound {
    One(Tree),
    Many(Vec<Tree>),
}

type Bindings = HashMap<String, Bound>;

impl Expander {
    pub(super) fn defmacro(&mut self, name: &str, rules: &[Tree]) -> R<()> {
        let mut out = Vec::new();
        for r in rules {
            let Tree::List(r) = r else { return Err(format!("qc: macro {name}: a rule is ((_ pattern...) template)")) };
            let [Tree::List(pattern), template] = r.as_slice() else { return Err(format!("qc: macro {name}: a rule is ((_ pattern...) template)")) };
            out.push(Rule { pattern: pattern.get(1..).unwrap_or_default().to_vec(), template: template.clone() });
        }
        self.macros.insert(name.into(), out);
        Ok(())
    }

    /// The use `items` (head included) rewritten by the first matching rule.
    pub(super) fn use_macro(&mut self, name: &str, items: &[Tree]) -> R<Tree> {
        let rules = &self.macros[name];
        let found = rules.iter().find_map(|r| {
            let mut b = Bindings::new();
            matches(&r.pattern, &items[1..], &mut b).then(|| (r.template.clone(), b))
        });
        let (template, b) = found.ok_or_else(|| format!("qc: no rule of macro {name} matches {items:?}"))?;
        let mut binders = Vec::new();
        introduced_binders(&template, &b, &mut binders);
        let renames: HashMap<String, String> = binders.into_iter().map(|n| (n.clone(), self.fresh(&n))).collect();
        let hygienic = rename_free(&template, &|s| renames.get(s).cloned());
        substitute(&hygienic, &b)
    }
}

fn matches(pattern: &[Tree], forms: &[Tree], b: &mut Bindings) -> bool {
    if let [Tree::Sym(v), Tree::Sym(e)] = pattern
        && e == ELLIPSIS
    {
        b.insert(v.clone(), Bound::Many(forms.to_vec()));
        return true;
    }
    match (pattern.split_first(), forms.split_first()) {
        (None, None) => true,
        (Some((p, ps)), Some((f, fs))) => one(p, f, b) && matches(ps, fs, b),
        _ => false,
    }
}

fn one(p: &Tree, f: &Tree, b: &mut Bindings) -> bool {
    match (p, f) {
        (Tree::Sym(s), _) if s == "_" => true,
        (Tree::Sym(v), _) => {
            b.insert(v.clone(), Bound::One(f.clone()));
            true
        }
        (Tree::List(ps), Tree::List(fs)) => matches(ps, fs, b),
        _ => p == f,
    }
}

/// The names `t` binds that are not pattern variables.
fn introduced_binders(t: &Tree, b: &Bindings, out: &mut Vec<String>) {
    let Tree::List(items) = t else { return };
    let mut add = |n: &Tree| {
        if let Tree::Sym(s) = n
            && !b.contains_key(s)
            && s != ELLIPSIS
            && !out.contains(s)
        {
            out.push(s.clone());
        }
    };
    match items.as_slice() {
        [Tree::Sym(h), Tree::List(bs), ..] if h == "let" => bs.iter().for_each(|x| if let Tree::List(p) = x { p.first().into_iter().for_each(&mut add) }),
        [Tree::Sym(h), Tree::List(ps), ..] if h == "fn" || h == "forin" => ps.iter().for_each(&mut add),
        [Tree::Sym(h), Tree::List(hd), ..] if h == "for" => hd.first().into_iter().for_each(&mut add),
        [Tree::Sym(h), Tree::List(bs), ..] if h == "let-values" => match bs.first() {
            Some(Tree::List(ns)) => ns.iter().for_each(&mut add),
            _ => {}
        },
        _ => {}
    }
    items.iter().for_each(|i| introduced_binders(i, b, out));
}

/// The template with each pattern variable replaced; `v ...` splices what `v` took.
fn substitute(t: &Tree, b: &Bindings) -> R<Tree> {
    match t {
        Tree::Sym(s) => match b.get(s) {
            Some(Bound::One(f)) => Ok(f.clone()),
            Some(Bound::Many(_)) => Err(format!("qc: macro variable {s} needs `...`")),
            None => Ok(t.clone()),
        },
        Tree::List(items) => {
            let mut out = Vec::new();
            let mut i = 0;
            while i < items.len() {
                match (&items[i], items.get(i + 1)) {
                    (Tree::Sym(v), Some(Tree::Sym(e))) if e == ELLIPSIS && matches!(b.get(v), Some(Bound::Many(_))) => {
                        if let Some(Bound::Many(fs)) = b.get(v) {
                            out.extend(fs.iter().cloned());
                        }
                        i += 2;
                    }
                    (x, _) => {
                        out.push(substitute(x, b)?);
                        i += 1;
                    }
                }
            }
            Ok(Tree::List(out))
        }
        _ => Ok(t.clone()),
    }
}
