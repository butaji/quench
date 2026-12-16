//! The one lowering: a block folds into any `Machine`.

use quench_machine::{Callee, Machine, Target};
use quench_stack::lazy::demand_held;

use crate::{BlockId, Language, LazyId, Node, Session, Span};

impl<L: Language> Session<'_, L> {
    /// Lowers `block` applied to `args` into `m`, demanding lazy blocks on the way.
    pub fn fold<M: Machine>(
        &mut self,
        block: BlockId,
        args: &[M::Value],
        m: &mut M,
    ) -> Result<Vec<M::Value>, L::Error> {
        match self.arena.node(block) {
            Node::Row(row) => {
                let signature = self.arena.signature(block);
                Ok(self
                    .language
                    .lower(self.arena.row_of(row), signature, args, m))
            }
            Node::Seq(span) => self.seq(span, args, m),
            Node::Par(span) => self.par(span, args, m),
            Node::Choose { then, otherwise } => self.choose(then, otherwise, args, m),
            Node::Loop(body) => self.repeat(block, body, args, m),
            Node::Call(callee) => {
                let signature = self.arena.signature(callee);
                Ok(m.call(Callee::Direct(callee.0), signature, args))
            }
            Node::Lazy(lazy) => {
                let resolved = self.demand(lazy)?;
                self.fold(resolved, args, m)
            }
        }
    }

    /// The block a lazy block stands for, loading or specializing it on first demand.
    pub fn demand(&mut self, lazy: LazyId) -> Result<BlockId, L::Error> {
        demand_held(self, &lazy)?;
        Ok(self
            .arena
            .resolved(lazy)
            .expect("a demanded block resolved"))
    }

    fn seq<M: Machine>(
        &mut self,
        span: Span,
        args: &[M::Value],
        m: &mut M,
    ) -> Result<Vec<M::Value>, L::Error> {
        let mut values = args.to_vec();
        for index in span.start..span.start + span.len {
            let child = self.arena.children(Span {
                start: index,
                len: 1,
            })[0];
            values = self.fold(child, &values, m)?;
        }
        Ok(values)
    }

    fn par<M: Machine>(
        &mut self,
        span: Span,
        args: &[M::Value],
        m: &mut M,
    ) -> Result<Vec<M::Value>, L::Error> {
        let (mut rest, mut results) = (args, Vec::new());
        for index in span.start..span.start + span.len {
            let child = self.arena.children(Span {
                start: index,
                len: 1,
            })[0];
            let (mine, others) = rest.split_at(self.arena.signature(child).params.len());
            results.extend(self.fold(child, mine, m)?);
            rest = others;
        }
        Ok(results)
    }

    fn choose<M: Machine>(
        &mut self,
        then: BlockId,
        otherwise: BlockId,
        args: &[M::Value],
        m: &mut M,
    ) -> Result<Vec<M::Value>, L::Error> {
        let signature = self.arena.signature(then).clone();
        let join = m.label(&signature.results);
        let arms = [then, otherwise].map(|_| m.label(&signature.params));
        let inputs = &args[1..];
        m.branch(
            args[0],
            Target {
                label: arms[0],
                args: inputs,
            },
            Target {
                label: arms[1],
                args: inputs,
            },
        );
        for (arm, label) in [then, otherwise].into_iter().zip(arms) {
            let params = m.enter(label);
            let results = self.fold(arm, &params, m)?;
            m.jump(Target {
                label: join,
                args: &results,
            });
        }
        Ok(m.enter(join))
    }

    fn repeat<M: Machine>(
        &mut self,
        block: BlockId,
        body: BlockId,
        args: &[M::Value],
        m: &mut M,
    ) -> Result<Vec<M::Value>, L::Error> {
        let state = self.arena.signature(block).params.clone();
        let (head, exit) = (m.label(&state), m.label(&state));
        m.jump(Target { label: head, args });
        let current = m.enter(head);
        let next = self.fold(body, &current, m)?;
        let (again, next) = next
            .split_first()
            .expect("a loop body yields its continue bit");
        m.branch(
            *again,
            Target {
                label: head,
                args: next,
            },
            Target {
                label: exit,
                args: next,
            },
        );
        Ok(m.enter(exit))
    }
}
