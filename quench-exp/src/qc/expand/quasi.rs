//! `(quasiquote x)`: `x` as data, with `(unquote e)` evaluated and `(unquote-splicing e)`'s list
//! spliced in. A template without splices builds with one `list`; one with splices appends to a
//! fresh list in order.

use super::{Expander, NIL, R};
use crate::block::{Atom, Head, Ref};

impl Expander<'_> {
    pub(super) fn quasi(&mut self, x: Ref) -> R<Ref> {
        match self.b.atom(x) {
            Atom::Sym(_) | Atom::Str(_) => Ok(self.form(Head::Quote, [x])),
            Atom::Nil => Ok(NIL),
            Atom::Node(_) => {
                let items = self.items(x).unwrap_or_default();
                if let Some(e) = self.operand(x, Head::Unquote) {
                    return self.expr(e);
                }
                if items.iter().any(|&i| self.operand(i, Head::UnquoteSplicing).is_some()) {
                    return self.spliced(&items);
                }
                let parts = items.into_iter().map(|i| self.quasi(i)).collect::<R<Vec<_>>>()?;
                Ok(self.form(Head::List, parts))
            }
            _ => Ok(x),
        }
    }

    /// `e` of `(head e)`.
    fn operand(&self, x: Ref, head: Head) -> Option<Ref> {
        match self.b.list(x)? {
            &[h, e] if h == Ref::head(head) => Some(e),
            _ => None,
        }
    }

    /// `(let ((q (list))) (push q item)... q)`, a splice pushing each of its items.
    fn spliced(&mut self, items: &[Ref]) -> R<Ref> {
        let q = self.fresh("q");
        let mut body = Vec::new();
        for &item in items {
            body.push(match self.operand(item, Head::UnquoteSplicing) {
                Some(e) => self.splice(q, e)?,
                None => {
                    let v = self.quasi(item)?;
                    self.append(q, v)
                }
            });
        }
        body.push(q);
        let empty = self.form(Head::List, []);
        let binding = self.list([q, empty]);
        let bindings = self.list([binding]);
        Ok(self.form(Head::Let, std::iter::once(bindings).chain(body)))
    }

    /// `(let ((l e)) (for (i 1 (len l)) (push q (get l i))))`.
    fn splice(&mut self, q: Ref, e: Ref) -> R<Ref> {
        let (l, i) = (self.fresh("l"), self.fresh("i"));
        let item = self.form(Head::Get, [l, i]);
        let push = self.append(q, item);
        let (first, len) = (self.int(1), self.form(Head::Len, [l]));
        let header = self.list([i, first, len]);
        let each = self.form(Head::For, [header, push]);
        let e = self.expr(e)?;
        let binding = self.list([l, e]);
        let bindings = self.list([binding]);
        Ok(self.form(Head::Let, [bindings, each]))
    }

    /// `(put! q (+ (len q) 1) v)`.
    fn append(&mut self, q: Ref, v: Ref) -> Ref {
        let (len, one) = (self.form(Head::Len, [q]), self.int(1));
        let next = self.form(Head::Add, [len, one]);
        self.form(Head::Put, [q, next, v])
    }
}
