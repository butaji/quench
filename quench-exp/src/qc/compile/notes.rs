//! Debug information derived from the forms themselves, as Lua's compiler derives it: each
//! operand an instruction can fail on is described from the expression it came from (a name
//! by how it resolves, `(get o "k")` as field 'k', a `send` as method 'm'), and `(at line e)`
//! gives `e`'s instructions their source line. A residual name `x%7` describes as `x`. Only a
//! chunk that has source lines (an `at`) describes a source: it alone gets notes and its name as
//! the messages' prefix.

use super::{Compiler, R, Var, string_literal};
use crate::proto::{VarKind, slot};
use crate::tree::Tree;

/// The separator of a generated name's source name and its uniquing suffix.
const UNIQUE: char = '%';

fn source_name(name: &str) -> &str {
    name.rfind(UNIQUE).map_or(name, |i| &name[..i])
}

impl Compiler<'_> {
    /// How messages name the value of `e`, when they do.
    fn info(&mut self, e: &Tree) -> R<Option<(VarKind, String)>> {
        Ok(match e {
            Tree::Sym(s) => {
                let kind = match self.resolve(s)? {
                    Var::Local(_) => VarKind::Local,
                    Var::Upval(_) => VarKind::Upvalue,
                    Var::Global => VarKind::Global,
                };
                Some((kind, source_name(s).to_string()))
            }
            Tree::List(items) => match items.as_slice() {
                [Tree::Sym(g), _, k] if g == "get" && !self.is_bound(g) => string_literal(k).map(|k| (VarKind::Field, String::from_utf8_lossy(k).into_owned())),
                _ => None,
            },
            _ => None,
        })
    }

    /// Describes operand `slot` of the instruction at `pc` as `e`, in a chunk that has a source.
    pub(super) fn note(&mut self, pc: usize, slot: u8, e: &Tree) -> R<()> {
        if !self.debug {
            return Ok(());
        }
        if let Some((kind, name)) = self.info(e)? {
            self.b().note(pc, slot, kind, &name);
        }
        Ok(())
    }

    /// Describes the operands of the instruction just emitted: `object`, then `second`.
    pub(super) fn note_operands(&mut self, object: &Tree, second: Option<&Tree>) -> R<()> {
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

    /// `(at line e)`: `e` compiled at source line `line`.
    pub(super) fn at(&mut self, line: &Tree, e: &Tree, dst: super::Dst) -> R<()> {
        let Tree::Int(line) = line else { return Err("qc: (at line e) needs a constant line".into()) };
        let line = u32::try_from(*line).map_err(|_| "qc: a line is a natural number")?;
        let before = self.b().line();
        self.b().set_line(line);
        let r = self.expr(e, dst);
        self.b().set_line(before);
        r
    }
}

/// Whether `forms` hold an `(at LINE e)`.
pub(super) fn has_lines(forms: &[Tree]) -> bool {
    forms.iter().any(|f| match f {
        Tree::List(items) => matches!(items.as_slice(), [Tree::Sym(s), Tree::Int(_), _] if s == "at") || has_lines(items),
        _ => false,
    })
}
