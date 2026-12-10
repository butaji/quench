//! The path predicates of a symbolic pass: a path's 1-or-0 share, the join of exclusive paths and
//! the poisoning of registers a path writes and the join leaves unread.
use super::*;

impl<'a> Graph<'a> {
    /// Poisons the registers written under a predicate other than `path`.
    pub(super) fn poison(guards: &mut Vec<(u16, Sym)>, file: &mut [Sym], path: Sym) -> Option<()> {
        let mut result = Some(());
        guards.retain(|&(register, written)| {
            if written == path {
                return true;
            }
            match file.get_mut(usize::from(register)) {
                Some(slot) => *slot = Sym::Poison,
                None => result = None,
            }
            false
        });
        result
    }

    /// `path && condition` of two 1-or-0 values.
    pub(super) fn and(&mut self, path: Sym, condition: Sym) -> Option<Sym> {
        if path == Sym::Const(1.0) {
            Some(condition)
        } else {
            self.node(
                SymOp::Number(quench_runtime::staged::BinaryClass::Arithmetic(
                    NumberArithmetic::Multiply,
                )),
                path,
                condition,
            )
        }
    }

    /// Adds the exclusive path `path`, with its share, into a join.
    pub(super) fn join(
        &mut self,
        slot: &mut Option<(Sym, f64)>,
        (path, share): (Sym, f64),
    ) -> Option<()> {
        *slot = Some(match *slot {
            None => (path, share),
            Some((_, other)) if other + share == 1.0 => (Sym::Const(1.0), 1.0),
            Some((other, other_share)) => (
                self.node(
                    SymOp::Number(quench_runtime::staged::BinaryClass::Arithmetic(
                        NumberArithmetic::Add,
                    )),
                    other,
                    path,
                )?,
                other_share + share,
            ),
        });
        Some(())
    }
}
