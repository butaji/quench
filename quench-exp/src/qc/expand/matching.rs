//! `(match e (pattern body...)... [(else body...)])`, lowered to one `cond` over the subject and
//! its head, each read once. Patterns: `_`; a name, which binds; a literal or `(quote d)`, compared
//! with `=`; `(H p...)`, a list of exactly that length whose head is the name `H`, its items
//! matching the `p`s.

use super::{Expander, R};
use crate::block::{Head, Kind, Ref};

/// The kind name of a list, as `kind` answers.
const LIST_KIND: &[u8] = b"table";

/// What a pattern requires of the value at a path, and the names it binds there.
#[derive(Default)]
struct Shape {
    tests: Vec<Ref>,
    binds: Vec<Ref>,
}

impl Expander<'_> {
    /// `(quote "s")`: the string literal of `bytes`.
    fn string(&mut self, bytes: &[u8]) -> Ref {
        let s = self.b.string(bytes);
        self.form(Head::Quote, [s])
    }

    /// `(= (kind at) "table")`.
    fn is_list(&mut self, at: Ref) -> Ref {
        let kind = self.form(Head::Kind, [at]);
        let table = self.string(LIST_KIND);
        self.form(Head::Same, [kind, table])
    }

    /// `(get at i)`.
    fn item(&mut self, at: Ref, i: i64) -> Ref {
        let i = self.int(i);
        self.form(Head::Get, [at, i])
    }

    /// `(let ((name init)) body...)`.
    fn let1(&mut self, name: Ref, init: Ref, body: impl IntoIterator<Item = Ref>) -> Ref {
        let binding = self.list([name, init]);
        let bindings = self.list([binding]);
        self.form(Head::Let, std::iter::once(bindings).chain(body))
    }

    pub(super) fn match_(&mut self, subject: Ref, clauses: &[Ref]) -> R<Ref> {
        let (s, h) = (self.fresh("s"), self.fresh("h"));
        let (is_list, first) = (self.is_list(s), self.item(s, 1));
        let head_of = self.form(Head::If, [is_list, first, super::NIL]);
        let mut arms = Vec::new();
        for &clause in clauses {
            let c = self.items(clause).ok_or("qc: a match clause is (pattern body...)")?;
            let (&pat, body) = c.split_first().ok_or("qc: an empty match clause")?;
            let body = body.iter().map(|&b| self.expr(b)).collect::<R<Vec<_>>>()?;
            if pat == Ref::head(Head::Else) {
                arms.push(self.list(std::iter::once(pat).chain(body)));
                continue;
            }
            let mut shape = Shape::default();
            self.pattern(pat, s, Some(h), &mut shape)?;
            let test = self.form(Head::And, shape.tests);
            let binds = self.list(shape.binds);
            let body = self.form(Head::Let, std::iter::once(binds).chain(body));
            arms.push(self.list([test, body]));
        }
        let subject = self.expr(subject)?;
        let cond = self.form(Head::Cond, arms);
        let inner = self.let1(h, head_of, [cond]);
        Ok(self.let1(s, subject, [inner]))
    }

    /// The tests and bindings of `pat` against the value at `at`; `known_head` names its head when
    /// already read.
    fn pattern(&mut self, pat: Ref, at: Ref, known_head: Option<Ref>, shape: &mut Shape) -> R<()> {
        if pat == Ref::head(Head::Wildcard) {
            return Ok(());
        }
        if pat.kind() == Kind::Sym {
            shape.binds.push(self.list([pat, at]));
            return Ok(());
        }
        let Some(items) = self.items(pat).filter(|_| !self.headed(pat, Head::Quote)) else {
            shape.tests.push(self.form(Head::Same, [at, pat]));
            return Ok(());
        };
        let Some((&h, parts)) = items.split_first().filter(|(h, _)| h.kind() == Kind::Sym) else {
            return Err(format!("qc: a list pattern is (Head p...): {}", self.text(pat)));
        };
        let head_value = match known_head {
            Some(k) => k,
            None => {
                shape.tests.push(self.is_list(at));
                self.item(at, 1)
            }
        };
        // The head's name as a string: the symbol's bytes, interned once for both.
        let name = Ref::of(Kind::Str, h.payload());
        let name = self.form(Head::Quote, [name]);
        shape.tests.push(self.form(Head::Same, [head_value, name]));
        let (len, n) = (self.form(Head::Len, [at]), self.int(items.len() as i64));
        shape.tests.push(self.form(Head::Same, [len, n]));
        for (i, &p) in parts.iter().enumerate() {
            let item = self.item(at, i as i64 + 2);
            self.pattern(p, item, None, shape)?;
        }
        Ok(())
    }
}
