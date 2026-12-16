//! Substitute argument origins through transparent tail calls. A callee
//! remains a solved body, so its own effects and exits still run normally.
use super::{Abstract, Body, Count, DecodeContext, Effect, ResidualProgram, Solution, Solved, closure};
use crate::bytecode::{Register, WideInstruction, unfold};
use crate::staged::abstract_bindings::ParameterHome;
use crate::staged::abstract_frame::Snapshot;
use crate::staged::{Allocation, Arguments, Callee, Invocation, Operation, Receiver};

type Row = Operation<(), ()>;

/// An edge that preserves the receiver and carries no implicit arguments.
struct Edge {
    target: u32,
    arguments: Arguments,
    returns: bool,
}

impl Edge {
    fn prove(ins: WideInstruction, ctx: DecodeContext<'_>, row: &Snapshot, undef: Option<Register>) -> Option<Self> {
        let Effect::Direct(target) = row.effect? else { return None };
        let site = Invocation::of(ins, ctx)?;
        let Receiver::Register(receiver) = site.receiver else { return None };
        if Some(receiver) != undef || site.forwards || !matches!(site.callee, Callee::Register(_)) {
            return None;
        }
        Some(Self { target, arguments: row.arguments.unwrap_or(site.arguments), returns: site.returns })
    }
}

/// A proof that the only observable operation in a body is calling
/// `target` with one unchanged input. Its constructor rejects every
/// prefix row except register transfers and static lexical plumbing.
#[derive(Clone, Copy)]
struct Forward {
    target: u32,
    parameter: u16,
}

/// Both forwarding and arithmetic composition need a plain, single-result activation.
pub(super) fn transparent(program: &ResidualProgram, body: &Solved) -> bool {
    let f = program.function(body.source as usize);
    body.count == Count::One && body.edge_checks.is_empty() && f.handlers.is_empty()
        && !f.rest && f.arguments_slot.is_none() && !f.kind.is_async() && !f.kind.is_generator()
}

struct Scope<'a> {
    stage: &'a Abstract,
    program: &'a ResidualProgram,
    ctx: DecodeContext<'a>,
}

impl Scope<'_> {
    fn rewrite(&self, s: &mut Solution, tails: &[Option<Forward>]) -> bool {
        let mut changed = false;
        for (index, body) in s.solved.iter_mut().enumerate() {
            let Some(body) = body else { continue };
            if !body.edge_checks.is_empty() { continue }
            let Some(source) = &s.bodies[body.source as usize] else { continue };
            let undef = self.program.function(body.source as usize).undefined_register;
            for (&ins, row) in source.code.iter().zip(&mut body.before) {
                let Some(row) = row else { continue };
                let Some(edge) = Edge::prove(ins, self.ctx, row, undef) else { continue };
                let Some(tail) = tails[edge.target as usize] else { continue };
                if tail.target != edge.target && tail.target as usize != index {
                    changed |= tail.apply(self.program, edge, row).is_some();
                }
            }
        }
        changed
    }

    fn prove(&self, body: &Solved, source: &Body<'_>) -> Option<Forward> {
        let f = self.program.function(body.source as usize);
        if !transparent(self.program, body) { return None }
        let end = body.before.iter().rposition(Option::is_some)?;
        // Only the entry block may supply the tail. A handler or a branch
        // could otherwise complete without entering it.
        if source.blocks.block_of[end] != 0 {
            return None;
        }
        let code = &source.code;
        let row = body.before[end].as_ref()?;
        let edge = Edge::prove(code[end], self.ctx, row, f.undefined_register)?;
        if !edge.returns || edge.arguments.count() != 1 {
            return None;
        }
        let mut input = edge.arguments.registers(&self.program.method_arguments).next()?;
        if row.slots[input.index()].integer_range().is_none() {
            return None;
        }
        for pc in (0..end).rev() {
            input = self.origin(body, pc, code[pc], input)?;
        }
        let parameter = unfold::parameter_homes(f).into_iter().find(|&(_, r)| r == input)
            .map(|(p, _)| p).or_else(|| self.promoted(body.source, input, f.params))?;
        Some(Forward { target: edge.target, parameter })
    }

    fn promoted(&self, owner: u32, input: Register, params: u16) -> Option<u16> {
        (0..params).find(|&p| matches!(self.stage.bindings().homes.get(&(owner, p)),
            Some(ParameterHome::Register(r)) if *r == input))
    }

    fn origin(&self, body: &Solved, pc: usize, ins: WideInstruction, input: Register) -> Option<Register> {
        if ins.returns_from_frame() || ins.writes_current_this() {
            return None;
        }
        let effect = body.before[pc].as_ref()?.effect;
        match (Row::decode_projected(ins, self.ctx, (|| (), ()), false)?, effect) {
            (Row::Move { destination, source }, None) => Some(if destination == input { source } else { input }),
            (Row::LoadCapture { destination, .. }, Some(Effect::Environment { value, write: false, .. }))
                if destination != input && closure(self.stage, value).is_some() => Some(input),
            (Row::Allocate { destination, allocation: Allocation::Closure { .. }, .. }, None)
                if destination != input => Some(input),
            (Row::LoadEnvLocal { destination, slot } | Row::LoadLocalPlain { destination, slot }, Some(Effect::Virtual))
                if matches!(self.stage.bindings().homes.get(&(body.source, slot)),
                    Some(ParameterHome::Register(r)) if *r == destination) => Some(input),
            _ => None,
        }
    }
}

impl Forward {
    fn apply(self, program: &ResidualProgram, edge: Edge, row: &mut Snapshot) -> Option<()> {
        let first = edge.arguments.registers(&program.method_arguments).nth(self.parameter as usize)?;
        if row.slots[first.index()].integer_range().is_none() {
            return None;
        }
        row.arguments = Some(Arguments::Window { first, count: 1 });
        row.effect = Some(Effect::Direct(self.target));
        Some(())
    }
}

pub(super) fn compose(stage: &Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>, s: &mut Solution) {
    if !stage.closed() || stage.escaped() || stage.bindings_escaped() {
        return;
    }
    let scope = Scope { stage, program, ctx };
    // One pass exposes another transparent tail. Bound work even on cycles.
    for _ in 0..super::MAX_VARIANTS {
        let tails: Vec<_> = s.solved.iter().map(|body| {
            let body = body.as_ref()?;
            let source = s.bodies[body.source as usize].as_ref()?;
            scope.prove(body, source)
        }).collect();
        if tails.iter().all(Option::is_none) {
            return;
        }
        if !scope.rewrite(s, &tails) { break }
    }
}
