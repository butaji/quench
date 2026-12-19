//! Debug information derived from the forms themselves, as Lua's compiler derives it: each
//! operand an instruction can fail on is described from the expression it came from (a name
//! by how it resolves, `(get o "k")` as field 'k', a `send` as method 'm'), and `(at line e)`
//! gives `e`'s instructions their source line. A residual name `x%7` describes as `x`. Only a
//! chunk that has source lines (an `at`) describes a source: it alone gets notes and its name as
//! the messages' prefix.

use super::{Compiler, R, Var};
use crate::block::{Atom, Blocks, Ref};
use crate::proto::{VarKind, slot};

/// The separator of a generated name's source name and its uniquing suffix.
const UNIQUE: char = '%';
/// The form that gives an expression its source line.
const AT: &str = "at";

fn source_name(name: &str) -> &str {
    name.rfind(UNIQUE).map_or(name, |i| &name[..i])
}

/// `(at LINE e)`'s line and `e`, in any store.
fn at_form(b: &Blocks, e: Ref) -> Option<(Ref, Ref)> {
    match b.form(e)? {
        (AT, &[line, inner]) if is_line(b, line) => Some((line, inner)),
        _ => None,
    }
}

/// Whether `line` is a constant line: `at`'s first operand when `at` is not a call.
pub(super) fn is_line(b: &Blocks, line: Ref) -> bool {
    matches!(b.atom(line), Atom::Int(_))
}

impl Compiler<'_> {
    /// `(at LINE e)`'s line and `e`, with `at` unshadowed.
    pub(super) fn at_form(&self, e: Ref) -> Option<(Ref, Ref)> {
        at_form(self.src, e).filter(|_| !self.is_bound(AT))
    }

    /// `e` compiled by `f` at source line `line`.
    pub(super) fn at_line<T>(&mut self, line: Ref, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        let Atom::Int(line) = self.src.atom(line) else { return Err("qc: (at line e) needs a constant line".into()) };
        let line = u32::try_from(line).map_err(|_| "qc: a line is a natural number")?;
        let before = self.b().line();
        self.b().set_line(line);
        let r = f(self);
        self.b().set_line(before);
        r
    }

    /// How messages name the value of `e`, when they do.
    fn info(&mut self, e: Ref) -> R<Option<(VarKind, String)>> {
        if let Some(s) = self.var_name(e) {
            let kind = match self.resolve(s)? {
                Var::Local(_) => VarKind::Local,
                Var::Upval(_) => VarKind::Upvalue,
                Var::Global => VarKind::Global,
            };
            return Ok(Some((kind, source_name(s).to_string())));
        }
        Ok(match self.src.form(e) {
            Some(("get", &[_, k])) if !self.is_bound("get") => self.string_literal(k).map(|k| (VarKind::Field, String::from_utf8_lossy(k).into_owned())),
            _ => None,
        })
    }

    /// Describes operand `slot` of the instruction at `pc` as `e`, in a chunk that has a source.
    pub(super) fn note(&mut self, pc: usize, slot: u8, e: Ref) -> R<()> {
        if !self.debug {
            return Ok(());
        }
        if let Some((kind, name)) = self.info(e)? {
            self.b().note(pc, slot, kind, &name);
        }
        Ok(())
    }

    /// Describes the operands of the instruction just emitted: `object`, then `second`.
    pub(super) fn note_operands(&mut self, object: Ref, second: Option<Ref>) -> R<()> {
        let pc = self.b().pc() - 1;
        self.note(pc, slot::OBJECT, object)?;
        second.map_or(Ok(()), |s| self.note(pc, slot::SECOND, s))
    }

    /// The callee of the call at `pc` is method `name`.
    pub(super) fn note_method(&mut self, pc: usize, name: &[u8]) {
        if !self.debug {
            return;
        }
        self.b().note(pc, slot::CALLEE, VarKind::Method, &String::from_utf8_lossy(name));
    }

}

/// Whether `forms` hold an `(at LINE e)`.
pub(super) fn has_lines(b: &Blocks, forms: &[Ref]) -> bool {
    forms.iter().any(|&f| at_form(b, f).is_some() || b.list(f).is_some_and(|items| has_lines(b, items)))
}
