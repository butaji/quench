//! Read the same Blocks as the compiler. Resolve writes before counting so a later
//! assignment (including one in a closure) invalidates only the binding it targets.

use crate::block::{Atom, Blocks, Ref};
use crate::qc::reader::read_all;
use std::collections::HashSet;

/// What the typed-residue count found in one residual: the residues, by the generic operation.
#[derive(Debug, Default)]
pub(crate) struct Residues {
    pub total: usize,
    pub first: String,
    pub by_op: std::collections::BTreeMap<String, usize>,
}

/// The generic operations of a residual: the universal value representation's dispatch. An
/// operation in this list is a residue when every one of its operands has a statically known type.
const GENERIC_OPS: &[&str] = &[
    "+", "-", "*", "/", "//", "%", "^", "<", ">", "<=", ">=", "=", "!=", "..", "kind", "es-add", "es-sub", "es-mul",
    "es-to-num", "es-to-str", "es-to-bool", "es-typeof", "jf-to-num", "jf-to-str", "jf-to-bool",
];

/// Operations whose result is a boolean whatever their operands: comparisons and `not`. (`kind`
/// is not one: its result is a tag, but it is itself the dispatch on a value of unknown type.)
const TYPED_RESULT_OPS: &[&str] = &["<", ">", "<=", ">=", "=", "!=", "not"];

#[derive(Default)]
struct Scope {
    // A binding's identity is its defining pair or loop specification, not its spelling.
    bindings: Vec<(Ref, Ref, bool)>,
    assigned: HashSet<Ref>,
    out: Option<Residues>,
}

impl Scope {
    fn binding(&self, name: Ref) -> Option<(Ref, bool)> {
        self.bindings.iter().rev().find(|&&(n, _, _)| n == name).map(|&(_, id, known)| (id, known))
    }

    fn sequence(&mut self, b: &Blocks, body: &[Ref]) -> bool {
        let mut known = false;
        for &x in body {
            known = self.walk(b, x);
        }
        known
    }

    fn scoped(&mut self, b: &Blocks, head: &str, spec: Ref, body: &[Ref]) -> bool {
        let saved = self.bindings.len();
        let items = b.list(spec).unwrap_or_default();
        match head {
            "let" => {
                for &pair in items {
                    if let Some(&[name, init]) = b.list(pair) {
                        let known = self.walk(b, init);
                        self.bindings.push((name, pair, known));
                    }
                }
            }
            "let-values" => {
                if let &[names, init] = items {
                    self.walk(b, init);
                    self.bindings.extend(b.list(names).unwrap_or_default().iter().map(|&name| (name, spec, false)));
                }
            }
            "letrec*" => {
                for &pair in items {
                    if let Some(&[name, _]) = b.list(pair) {
                        self.bindings.push((name, pair, false));
                    }
                }
                for &pair in items {
                    if let Some(&[_, init]) = b.list(pair) {
                        self.walk(b, init);
                    }
                }
            }
            "for" => {
                if let Some((&name, bounds)) = items.split_first() {
                    self.sequence(b, bounds);
                    let int = |&x: &Ref| matches!(b.atom(x), Atom::Int(_));
                    let known = bounds.first().is_some_and(int) && bounds.get(2).is_none_or(int);
                    self.bindings.push((name, spec, known));
                }
            }
            _ => self.bindings.extend(items.iter().map(|&name| (name, spec, false))),
        }
        let known = self.sequence(b, body);
        self.bindings.truncate(saved);
        head == "let" && known
    }

    fn walk(&mut self, b: &Blocks, e: Ref) -> bool {
        if let Some(name) = b.sym(e) {
            return name == "nil" || self.binding(e).is_some_and(|(id, k)| k && !self.assigned.contains(&id));
        }
        let Some(items) = b.list(e) else { return true };
        let Some((head, args)) = b.form(e) else {
            self.sequence(b, items);
            return false;
        };
        match (head, args) {
            ("quote", [_]) => return true,
            ("do" | "at", _) => return self.sequence(b, args),
            ("let" | "let-values" | "letrec*" | "for" | "fn" | "define", [spec, body @ ..]) => return self.scoped(b, head, *spec, body),
            ("set!", [name, ..]) => self.assign(*name),
            ("set-values!", [names, ..]) => {
                for &name in b.list(*names).unwrap_or_default() {
                    self.assign(name);
                }
            }
            _ => {}
        }
        let mut known = !args.is_empty();
        for &x in args {
            known &= self.walk(b, x);
        }
        if known && GENERIC_OPS.contains(&head) && let Some(out) = &mut self.out {
            if out.total == 0 {
                b.write(e, 0, &mut out.first);
            }
            out.total += 1;
            *out.by_op.entry(head.to_string()).or_default() += 1;
        }
        TYPED_RESULT_OPS.contains(&head) || matches!(head, "int+" | "int-" | "int*" | "float/")
            || (known && matches!(head, "+" | "-" | "*"))
    }

    fn assign(&mut self, name: Ref) {
        if let Some((id, _)) = self.binding(name) {
            self.assigned.insert(id);
        }
    }
}

pub(super) fn try_residues(text: &str) -> Result<Residues, String> {
    let mut b = Blocks::default();
    let program = read_all(&mut b, text.as_bytes())?;
    let forms = b.list(program).unwrap();
    let mut scope = Scope::default();
    scope.sequence(&b, forms);
    scope.out = Some(Residues::default());
    scope.sequence(&b, forms);
    Ok(scope.out.unwrap())
}
