//! Replace a private record with its only varying numeric field.
//! The allocation, every transport edge and every consumer must agree.
//! Prove the entire substitution before changing any row.
mod borrowed;
pub(super) use borrowed::replace_borrowed;
use super::{Abstract, Atom, Effect, ProgramSet, Slot, Solved, views::single};
use crate::bytecode::{Register, WideInstruction};
use crate::compile::liveness::{RegisterSet, transfer};
use crate::staged::abstract_frame::Access;
use crate::staged::{Arguments, Invocation, Operation, abstract_stage::Site};
use crate::staged::abstract_host::numbers::exact_number;
use std::collections::BTreeMap;

struct Payload {
    constants: BTreeMap<Atom, crate::Value>,
    site: Site,
    atom: Atom,
    /// Joined facts only. Each dynamic instance carries its own argument in the
    /// original record register, including across loop iterations.
    value: Slot,
    input: Register,
    owner: usize,
}

enum Use {
    Transport,
    Replace(Effect),
}

struct Edit {
    body: usize,
    pc: usize,
    effect: Effect,
}

pub(super) fn replace(stage: &mut Abstract, set: &ProgramSet<'_>, solution: &mut super::Solution) {
    let solved = &mut solution.solved;
    if !stage.closed()
        || !stage.typed_keys()
        || stage.bare.is_none()
        || stage.escaped()
        || !solved[solution.entry].as_ref().is_some_and(|b| b.count == super::Count::Zero)
    {
        return;
    }
    for owner in 0..solved.len() {
        let Some(body) = &solved[owner] else { continue };
        let Some(payload) = Payload::constructor(stage, set, body, owner) else {
            continue;
        };
        if let Some(mut edits) = payload.prove(stage, set, solved) {
            if let Some(edit) = payload.tail_descriptor(stage, set, body) {
                edits.push(edit);
            }
            payload.apply(stage, solved, edits);
        }
    }
}

/// Once all reads have been resolved, a private publication may itself
/// be dead. Use the same definition, sweep and identity proofs as a
/// forwarded field. Keep all operand computations and their effects.
pub(super) fn discard_unread(stage: &Abstract, program: &crate::ResidualProgram,
    context: super::DecodeContext<'_>, solution: &mut super::Solution) {
    for (owner, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        for block in &source.blocks.ranges {
            let pc = block.start;
            let Some(ins) = source.code.get(pc) else { continue };
            if matches!(ins.op(), crate::bytecode::Op::SetField | crate::bytecode::Op::Move) {
                let _ = discard_publication(stage, (program, source), context, body, (owner, pc),
                    &solution.readers, &solution.proofs);
            }
        }
    }
}

fn discard_publication(stage: &Abstract, pair: (&crate::ResidualProgram, &super::Body<'_>),
    context: super::DecodeContext<'_>, body: &mut Solved, at: (usize, usize),
    readers: &super::Readers, proofs: &super::Proofs) -> Option<()> {
    use crate::staged::abstract_objects::ELEMENTS;
    let (program, source) = pair;
    let pc = at.1;
    let ins = source.code[pc];
    use crate::bytecode::Op;
    let row = body.before[pc].as_ref()?;
    // A scalarized owner publishes into a register instead of a cell.
    // Both destinations must have no surviving observer.
    let (buffer, site) = match ins.op() {
        Op::Move if row.effect.is_none() && !ins.returns_from_frame() => {
                let src = ins.register_b();
                (src, single(stage, row.slots[src.index()])?)
            }
        Op::SetField => {
            let store = super::Store::child(stage, pc, ins, row)?;
            let site = single(stage, store.value)?;
            if site == store.site || readers.observers(store.site, store.dependency()).next().is_some() {
                return None
            }
            (ins.register_a(), site)
        }
        _ => return None,
    };
    if readers.observers(site, ELEMENTS).next().is_some()
        || !source.dead_at(program, body.source, pc + 1, buffer) { return None }
    let (block, write) = source.published_sweep(context, &body.before, pc, buffer)?;
    let (target, _) = super::Store::integer_write(stage, source.code[write], body.before[write].as_ref()?, None)?;
    if target != site { return None }
    let (make, input) = super::Forward::payload(stage, site, None, buffer, block, &body.before,
        &source.code, context, Some(proofs))?;
    let mut retired = Vec::new();
    if ins.op() == Op::Move {
        unread_transport(stage, pair, body, pc, site, &mut retired)?;
    }
    carry(stage, pair, body, at, site, make, input, write, None, &[])?;
    for point in [write, pc].into_iter().chain(retired) {
        body.before[point].as_mut().unwrap().effect = Some(Effect::Virtual);
    }
    Some(())
}

/// Follow one live reference through register moves. Each move must
/// consume the previous reference. Only private integer stores can use
/// the buffer, and their key and value computations stay in place.
fn unread_transport(stage: &Abstract, (program, source): (&crate::ResidualProgram, &super::Body<'_>),
    body: &Solved, pc: usize, site: Site, retired: &mut Vec<usize>) -> Option<()> {
    use crate::bytecode::Op;
    let mut live = source.code[pc].register_a();
    for at in pc + 1..source.code.len() {
        if source.dead_at(program, body.source, at, live) { return Some(()) }
        let ins = source.code[at];
        if ins.returns_from_frame() || !super::prepared::linear(program, source, body, at) { return None }
        let row = body.before[at].as_ref()?;
        match ins.op() {
            Op::Move if ins.register_b() == live => {
                if row.effect.is_some() || !source.dead_at(program, body.source, at + 1, live) {
                    return None
                }
                live = ins.register_a();
            }
            Op::SetIndex if ins.register_b() == live => {
                let (target, _) = super::Store::integer_write(stage, ins, row, None)?;
                if target != site { return None }
            }
            _ => {
                if !super::Store::preserves(live, stage, ins, row) { return None }
                let (uses, _) = transfer(ins, program, &program.field_sites, &program.superinstructions);
                if uses.contains(live.index()) { return None }
                continue
            }
        }
        retired.push(at);
    }
    None
}

/// A private literal can carry its numeric payload across a sweep.
/// Only transports, discharged writes and the final lookup may
/// consume the record. No remaining alias may observe its identity.
pub(super) fn carry(stage: &Abstract, (program, source): (&crate::ResidualProgram, &super::Body<'_>),
    body: &mut Solved, (owner, end): (usize, usize), site: Site, make: usize,
    input: Register, write: usize, publication: Option<usize>, effects: &[super::CopyEffect]) -> Option<()> {
    use crate::bytecode::Op;
    let alloc = source.code[make];
    if alloc.returns_from_frame()
        || u32::from(program.function(body.source as usize).registers) > RegisterSet::BITS
        || super::quiet::literal(stage, body, make, alloc)? != site { return None }
    let row = body.before[make].as_ref()?;
    let inputs = match (alloc.op(), row.effect) {
        (Op::MakeObjectLiteral, None) => stage.literal_inputs(site)?.collect(),
        // Forward::field mapped the callee's single field to its actual argument.
        (Op::Call, Some(Effect::Direct(_))) => BTreeMap::from([(stage.literal_inputs(site)?.next()?.0, input)]),
        _ => return None,
    };
    let payload = Payload::select(site, owner, inputs, &row.slots)?;
    if payload.input != input { return None }
    for pc in make + 1..end {
        let ins = source.code[pc];
        let row = body.before[pc].as_ref()?;
        if pc == write || Some(pc) == publication { continue }
        if ins.op() == Op::SetIndex && effects.iter().any(|e|
            matches!(e, super::CopyEffect::Write { pc: at, site: target } if *at == pc && *target == site))
        { continue }
        // A forwarded lookup reads its scalar source. Its original
        // receiver can still contain a wider, pre-forwarding site set.
        match row.effect {
            Some(Effect::Virtual) => continue,
            Some(Effect::Alias(reg)) if matches!(ins.op(), Op::GetField | Op::GetIndex) => {
                if !row.slots[reg.index()].ty.is_int32() { return None }
                continue
            }
            _ => {}
        }
        let (reads, _) = transfer(ins, program, &program.field_sites, &program.superinstructions);
        for reg in reads.members() {
            if !stage.sites(row.slots.get(reg)?.value).contains(&site) { continue }
            if ins.op() != Op::Move || row.effect.is_some() || single(stage, row.slots[reg])? != site {
                return None
            }
        }
    }
    let row = body.before[end].as_ref()?;
    for reg in 0..row.slots.len() {
        let r = Register::from_raw(reg as u16);
        if stage.sites(row.slots[reg].value).contains(&site) && source.code[end].register_a() != r
            && !source.dead_at(program, body.source, end + 1, r) { return None }
    }
    body.before[make].as_mut()?.effect = Some(Effect::Alias(input));
    for row in body.before[make + 1..=end].iter_mut().flatten() {
        payload.rewrite(stage, &mut row.slots);
    }
    for frame in body.entries.iter_mut().flatten() {
        payload.rewrite(stage, &mut frame.slots);
    }
    Some(())
}

impl Payload {
    /// The erased receiver is the only value leaving this activation.
    /// A freshly constructed descriptor passed straight to its folded
    /// tail call therefore has no remaining observer.
    fn tail_descriptor(&self, stage: &mut Abstract, set: &ProgramSet<'_>, body: &Solved) -> Option<Edit> {
        let pc = body.before.len().checked_sub(2)?;
        let Effect::EmptyRecord(site) = body.before[pc].as_ref()?.effect? else { return None };
        let Effect::Alias(source) = body.before[pc + 1].as_ref()?.effect? else { return None };
        if !stage.static_descriptor(site) {
            return None;
        }
        let mut code = set.record(body.source).instructions().skip(pc);
        let alloc = code.next()?;
        let Operation::Allocate { destination, .. } = Operation::<(), ()>::decode_literal(alloc, || ())?
        else {
            return None;
        };
        let call = Invocation::of(code.next()?, set.context(body.source))?;
        let Arguments::Window { first, count: 2 } = call.arguments else { return None };
        if !call.returns
            || call.forwards
            || alloc.returns_from_frame()
            || first != source
            || first.offset(1) != destination
        {
            return None;
        }
        let row = body.before[pc + 1].as_ref()?;
        if single(stage, row.slots[source.index()])? != self.site
            || single(stage, row.slots[destination.index()])? != site
        {
            return None;
        }
        Some(Edit { body: self.owner, pc, effect: Effect::Virtual })
    }

    /// A straight-line prefix initializes a fresh record from arguments.
    /// One register carries the varying field. The rest must be exact.
    fn constructor(stage: &Abstract, set: &ProgramSet<'_>, body: &Solved, owner: usize) -> Option<Self> {
        let (site, destination) = Self::fresh(stage, set, body)?;
        if !stage.typed_table(site) || single(stage, body.returned)? != site {
            return None;
        }
        let first = body.before.first()?.as_ref()?;
        let inputs = Self::initializers(stage, set, body, site, destination)?;
        Self::select(site, owner, inputs, &first.slots)
    }

    fn fresh(stage: &Abstract, set: &ProgramSet<'_>, body: &Solved) -> Option<(Site, Register)> {
        let Effect::EmptyRecord(site) = body.before.first()?.as_ref()?.effect? else { return None };
        if stage.objects.released.contains(site as usize) { return None }
        let function = set.record(body.source);
        let alloc = function.instructions().next()?;
        let Operation::Allocate { allocation, destination, .. } =
            Operation::<(), ()>::decode_literal(alloc, || ())?
        else {
            return None;
        };
        allocation.empty_kind()?;
        Some((site, destination))
    }

    fn initializers(
        stage: &Abstract,
        set: &ProgramSet<'_>,
        body: &Solved,
        site: Site,
        destination: Register,
    ) -> Option<BTreeMap<Atom, Register>> {
        let function = set.record(body.source);
        let code = function.instructions().skip(1);
        let mut inputs = BTreeMap::new();
        for (pc, ins) in (1..).zip(code) {
            let row = body.before[pc].as_ref()?;
            let Some(Effect::Field { base, atom, access: Access::Store(input) }) = row.effect else {
                break;
            };
            let Operation::SetField { base: Some(dst), .. } =
                Operation::<(), ()>::decode(ins, set.context(body.source))? else { return None };
            if dst != destination || input == dst || input.index() >= usize::from(function.params)
                || body.leaders.contains(pc) || ins.returns_from_frame()
            {
                return None;
            }
            if single(stage, base)? != site || single(stage, row.slots[dst.index()])? != site
                || inputs.insert(atom, input).is_some()
            {
                return None;
            }
        }
        Some(inputs)
    }

    fn select(
        site: Site,
        owner: usize,
        inputs: BTreeMap<Atom, Register>,
        slots: &crate::staged::abstract_frame::Registers,
    ) -> Option<Self> {
        let (&fallback, &reg) = inputs.first_key_value()?;
        let mut selected = None;
        let mut constants = BTreeMap::new();
        for (atom, input) in inputs {
            let value = *slots.get(input.index())?;
            if !value.ty.is_int32() {
                return None;
            }
            if let Some(number) = exact_number(value) {
                constants.insert(atom, number);
            } else if selected.replace((atom, input, value)).is_some() {
                return None;
            }
        }
        let (atom, input, value) = selected.unwrap_or_else(|| {
            constants.remove(&fallback);
            (fallback, reg, slots[reg.index()])
        });
        Some(Self { site, atom, value, input, owner, constants })
    }

    fn stores(&self) -> std::ops::RangeInclusive<usize> {
        1..=1 + self.constants.len()
    }

    fn touches(&self, stage: &Abstract, slot: Slot) -> bool {
        stage.reachable_sites(slot.value).contains(&self.site)
    }

    fn prove(&self, stage: &Abstract, set: &ProgramSet<'_>, solved: &[Option<Solved>]) -> Option<Vec<Edit>> {
        let mut edits = vec![Edit { body: self.owner, pc: 0, effect: Effect::Alias(self.input) }];
        edits.extend(self.stores().map(|pc| Edit {
            body: self.owner, pc, effect: Effect::Virtual,
        }));
        for (index, body) in solved.iter().enumerate() {
            let Some(body) = body else { continue };
            self.check_body(stage, set, solved, index, body, &mut edits)?;
        }
        Some(edits)
    }

    fn check_body(
        &self,
        stage: &Abstract,
        set: &ProgramSet<'_>,
        solved: &[Option<Solved>],
        index: usize,
        body: &Solved,
        edits: &mut Vec<Edit>,
    ) -> Option<()> {
        let function = set.record(body.source);
        let (p, _) = set.function(body.source);
        if u32::from(function.registers) > RegisterSet::BITS
            || body.exits.abrupt.is_some_and(|v| self.touches(stage, v))
            || (self.touches(stage, body.returned) && index != self.owner)
        {
            return None;
        }
        for (pc, ins) in function.instructions().enumerate() {
            let Some(row) = &body.before[pc] else {
                continue;
            };
            if index == self.owner && self.stores().contains(&pc) {
                continue;
            }
            if self.touches(stage, row.this) {
                return None;
            }
            let (reads, _) = transfer(ins, p, &p.field_sites, &p.superinstructions);
            for reg in reads.members() {
                if !self.observed(stage, *row.slots.get(reg)?)? {
                    continue;
                }
                let source = Register::from_raw(reg as u16);
                let use_of = self.consumer(stage, set, solved, body, (pc, ins), source)?;
                if let Use::Replace(effect) = use_of {
                    edits.push(Edit { body: index, pc, effect });
                }
            }
        }
        Some(())
    }

    fn observed(&self, stage: &Abstract, slot: Slot) -> Option<bool> {
        if !self.touches(stage, slot) {
            return Some(false);
        }
        (single(stage, slot)? == self.site).then_some(true)
    }

    fn call(
        &self,
        stage: &Abstract,
        set: &ProgramSet<'_>,
        solved: &[Option<Solved>],
        call: Invocation,
        effect: Effect,
        source: Register,
    ) -> Option<Use> {
        let Arguments::Window { first, count } = call.arguments else {
            return None;
        };
        let position = (0..count).find(|&i| first.offset(i) == source)?;
        if call.forwards {
            return None;
        }
        match effect {
            Effect::Direct(target) => {
                let target = solved.get(target as usize)?.as_ref()?;
                if usize::from(count) != usize::from(set.record(target.source).params) {
                    return None;
                }
                let entry = target.before.first()?.as_ref()?;
                let parameter = *entry.slots.get(usize::from(position))?;
                (single(stage, parameter)? == self.site).then_some(Use::Transport)
            }
            Effect::Alias(reg) if reg == source => Some(Use::Transport),
            _ => None,
        }
    }

    /// A known method needs no receiver lookup. Its direct call still
    /// executes, with the same payload substitution in the callee.
    fn consumer(
        &self,
        stage: &Abstract,
        set: &ProgramSet<'_>,
        solved: &[Option<Solved>],
        body: &Solved,
        (pc, ins): (usize, WideInstruction),
        source: Register,
    ) -> Option<Use> {
        let row = body.before[pc].as_ref()?;
        let context = set.context(body.source);
        if let Some(call) = Invocation::of(ins, context) {
            return self.call(stage, set, solved, call, row.effect?, source);
        }
        match Operation::<(), ()>::decode(ins, context)? {
            Operation::Move { source: from, .. } if from == source => Some(Use::Transport),
            Operation::Return { .. } => Some(Use::Transport),
            Operation::GetField { base, destination, .. } if base.register_index()? == source => {
                let Effect::Field { atom, .. } = row.effect? else {
                    return None;
                };
                if atom == self.atom {
                    return Some(Use::Replace(Effect::Alias(source)));
                }
                if let Some(&value) = self.constants.get(&atom) {
                    return Some(Use::Replace(Effect::Constant(value)));
                }
                super::closure(stage, body.normal_result(pc, ins, destination)?)?;
                Some(Use::Replace(Effect::Virtual))
            }
            _ => None,
        }
    }

    fn apply(&self, stage: &Abstract, solved: &mut [Option<Solved>], edits: Vec<Edit>) {
        for Edit { body, pc, effect } in edits {
            solved[body].as_mut().unwrap().before[pc].as_mut().unwrap().effect = Some(effect);
        }
        for body in solved.iter_mut().flatten() {
            if single(stage, body.returned) == Some(self.site) {
                body.returned = self.value;
            }
            for frame in body.entries.iter_mut().flatten() {
                self.rewrite(stage, &mut frame.slots);
            }
            for row in body.before.iter_mut().flatten() {
                self.rewrite(stage, &mut row.slots);
                if let Some(after) = row.returned.as_deref_mut() {
                    self.rewrite(stage, &mut after.slots);
                }
            }
        }
    }

    fn rewrite(&self, stage: &Abstract, slots: &mut crate::staged::abstract_frame::Registers) {
        for index in 0..slots.len() {
            if single(stage, slots[index]) == Some(self.site) {
                slots[index] = self.value;
            }
        }
    }
}
