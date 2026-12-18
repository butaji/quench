//! `(quasiquote x)`: `x` as data, with `(unquote e)` evaluated and `(unquote-splicing e)`'s list
//! spliced in. A template without splices builds with one `list`; one with splices appends to a
//! fresh list in order.

use super::{Expander, R, form, head};
use crate::tree::Tree;

impl Expander {
    pub(super) fn quasi(&mut self, x: &Tree) -> R<Tree> {
        match x {
            Tree::Sym(_) => Ok(form("quote", [x.clone()])),
            Tree::List(items) => match head(x) {
                Some(("unquote", [e])) => self.expr(e),
                _ if items.iter().any(is_splice) => self.spliced(items),
                _ => Ok(form("list", items.iter().map(|i| self.quasi(i)).collect::<R<Vec<_>>>()?)),
            },
            _ => Ok(x.clone()),
        }
    }

    /// `(let ((q (list))) (push q item)... q)`, a splice pushing each of its items.
    fn spliced(&mut self, items: &[Tree]) -> R<Tree> {
        let q = Tree::Sym(self.fresh("q"));
        let mut body = Vec::new();
        for item in items {
            body.push(match head(item) {
                Some(("unquote-splicing", [e])) => {
                    let (l, i) = (Tree::Sym(self.fresh("l")), Tree::Sym(self.fresh("i")));
                    let push = append(&q, form("get", [l.clone(), i.clone()]));
                    let each = form("for", [Tree::List(vec![i, Tree::Int(1), form("len", [l.clone()])]), push]);
                    form("let", [Tree::List(vec![Tree::List(vec![l, self.expr(e)?])]), each])
                }
                _ => append(&q, self.quasi(item)?),
            });
        }
        body.push(q.clone());
        Ok(form("let", std::iter::once(Tree::List(vec![Tree::List(vec![q, form("list", [])])])).chain(body)))
    }
}

fn is_splice(item: &Tree) -> bool {
    matches!(head(item), Some(("unquote-splicing", [_])))
}

/// `(put! q (+ (len q) 1) v)`.
fn append(q: &Tree, v: Tree) -> Tree {
    form("put!", [q.clone(), form("+", [form("len", [q.clone()]), Tree::Int(1)]), v])
}
