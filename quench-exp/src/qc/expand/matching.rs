//! `(match e (pattern body...)... [(else body...)])`, lowered to one `cond` over the subject and
//! its head, each read once. Patterns: `_`; a name, which binds; a literal or `(quote d)`, compared
//! with `=`; `(H p...)`, a list of exactly that length whose head is the name `H`, its items
//! matching the `p`s.

use super::{Expander, R, form, head};
use crate::tree::Tree;

/// What a pattern requires of the value at a path, and the names it binds there.
#[derive(Default)]
struct Shape {
    tests: Vec<Tree>,
    binds: Vec<Tree>,
}

impl Expander {
    pub(super) fn match_(&mut self, subject: &Tree, clauses: &[Tree]) -> R<Tree> {
        let s = Tree::Sym(self.fresh("s"));
        let h = Tree::Sym(self.fresh("h"));
        let is_list = form("=", [form("kind", [s.clone()]), Tree::Str(b"table".to_vec())]);
        let head_of = form("if", [is_list, form("get", [s.clone(), Tree::Int(1)]), Tree::Nil]);
        let mut arms = Vec::new();
        for clause in clauses {
            let Tree::List(c) = clause else { return Err("qc: a match clause is (pattern body...)".into()) };
            let (pat, body) = c.split_first().ok_or("qc: an empty match clause")?;
            let body = body.iter().map(|b| self.expr(b)).collect::<R<Vec<_>>>()?;
            if matches!(pat, Tree::Sym(e) if e == "else") {
                arms.push(Tree::List(std::iter::once(pat.clone()).chain(body).collect()));
                continue;
            }
            let mut shape = Shape::default();
            pattern(pat, &s, Some(&h), &mut shape)?;
            let test = form("and", shape.tests);
            let body = form("let", std::iter::once(Tree::List(shape.binds)).chain(body));
            arms.push(Tree::List(vec![test, body]));
        }
        let subject = self.expr(subject)?;
        let binds = Tree::List(vec![Tree::List(vec![s, subject])]);
        let inner = form("let", [Tree::List(vec![Tree::List(vec![h, head_of])]), form("cond", arms)]);
        Ok(form("let", [binds, inner]))
    }
}

/// The tests and bindings of `pat` against the value at `at`; `known_head` names its head when
/// already read.
fn pattern(pat: &Tree, at: &Tree, known_head: Option<&Tree>, shape: &mut Shape) -> R<()> {
    match pat {
        Tree::Sym(s) if s == "_" => {}
        Tree::Sym(_) => shape.binds.push(Tree::List(vec![pat.clone(), at.clone()])),
        Tree::List(items) if !matches!(head(pat), Some(("quote", _))) => {
            let Some((Tree::Sym(h), parts)) = items.split_first() else { return Err(format!("qc: a list pattern is (Head p...): {pat:?}")) };
            let head_value = match known_head {
                Some(k) => k.clone(),
                None => {
                    shape.tests.push(form("=", [form("kind", [at.clone()]), Tree::Str(b"table".to_vec())]));
                    form("get", [at.clone(), Tree::Int(1)])
                }
            };
            shape.tests.push(form("=", [head_value, Tree::Str(h.as_bytes().to_vec())]));
            shape.tests.push(form("=", [form("len", [at.clone()]), Tree::Int(items.len() as i64)]));
            for (i, p) in parts.iter().enumerate() {
                pattern(p, &form("get", [at.clone(), Tree::Int(i as i64 + 2)]), None, shape)?;
            }
        }
        _ => shape.tests.push(form("=", [at.clone(), pat.clone()])),
    }
    Ok(())
}
