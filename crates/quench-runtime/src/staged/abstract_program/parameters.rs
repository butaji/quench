//! Resolve the homes of lexical parameters after the call and binding fixpoint.
//! A private load can start in its destination. A shared cell may carry a
//! receiver across activations only with a unique identity or a proof
//! that every read belongs to the current invocation.
mod extent;
mod inputs;
use super::{Abstract, DecodeContext, Effect, ResidualProgram, Slot, Solution, Solved, views};
use crate::bytecode::{Register, WideInstruction, unfold};
use crate::compile::liveness::{RegisterSet, transfer};
use crate::staged::abstract_bindings::{Binding, ParameterHome};
use crate::staged::abstract_objects::Position;
use crate::staged::{CallOperation, Invocation, Operation};
use crate::staged::proofs::{ClosedRep, rep_of_slot};

type Row = Operation<(), ()>;
type Point = (usize, usize);

enum Supply {
    Copy(Point),
    Borrow(u16),
}

struct Parameter {
    owner: u32,
    slot: u16,
    value: Slot,
}

#[derive(Default)]
struct Uses {
    store: Option<Point>,
    locals: Vec<Point>,
    captures: Vec<Point>,
    rejected: bool,
}

#[derive(Default)]
struct Owner {
    bodies: usize,
    calls: Vec<Point>,
    slots: std::collections::BTreeMap<u16, Uses>,
}

impl Solution {
    pub(super) fn placed(mut self, stage: &mut Abstract, set: &super::ProgramSet<'_>) -> Self {
        if (stage.bare.is_some() || stage.host_names.is_some()) && set.programs().count() == 1 {
            let entry = self.entry as u32;
            let (program, _) = set.function(entry);
            if stage.closed() && !stage.escaped() {
                super::scalarize::coincident_tests(stage, program, set.context(entry), &mut self);
            }
            if stage.bare.is_none() && stage.closed() && !stage.escaped()
                && self.solved[self.entry].as_ref().is_some_and(|b| b.returned.ty == super::Type::UNDEFINED)
            {
                super::observers::discard(stage, program, &mut self);
                super::method::fold(stage, program, set.context(entry), &mut self);
                super::nested::fold(stage, program, set.context(entry), &mut self);
                // A constructor can absorb a nested lookup only while the
                // child read still names its receiver and field.
                super::observers::discard_private(stage, program, set.context(entry), &mut self);
                super::forward::fields(stage, program, set.context(entry), &mut self);
                super::scalarize::literals(stage, program, set.context(entry), &mut self);
                super::receivers::unread_defaults(stage, program, &mut self);
            }
            place(stage, program, set.context(entry), &mut self);
            super::payload::replace_borrowed(stage, set, &mut self.solved);
            super::tails::compose(stage, program, set.context(entry), &mut self);
            super::sums::compose(stage, program, set.context(entry), &mut self);
            // Reductions consume the same composed target and argument window as Emit.
            super::reduction::shorten(stage, program, set.context(entry), &mut self);
            inputs::place(stage, program, set.context(entry), &mut self);
        }
        self
    }
}

#[cold]
fn place(
    stage: &mut Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>, s: &mut Solution,
) {
    if !stage.closed() || stage.escaped() || stage.bindings_escaped() {
        return;
    }
    let mut owners: Vec<_> = program.functions.iter().map(|_| Owner::default()).collect();
    for (index, body) in s.solved.iter().enumerate() {
        let Some(body) = body else { continue };
        owners[body.source as usize].bodies += 1;
        let Some(source) = &s.bodies[body.source as usize] else { return };
        for (pc, row) in body.before.iter().enumerate() {
            let Some(row) = row else { continue };
            let point = (index, pc);
            if let Some(Effect::Direct(target)) = row.effect {
                let Some(callee) = &s.solved[target as usize] else { return };
                owners[callee.source as usize].calls.push(point);
            }
            let ins = source.code[pc];
            let op = Row::decode(ins, ctx);
            observe(stage, &mut owners, body.source, point, ins, op);
        }
    }
    for id in call_order(s) {
        let owner = std::mem::take(&mut owners[id]);
        if id != s.entry && owner.bodies == 1 && !owner.calls.is_empty() && !stage.objects.callbacks.contains(id) {
            owner.resolve(id as u32, stage, program, ctx, s);
        }
    }
}

/// A forwarded cell borrows the caller's already-proved home. Visit the
/// actual call graph first, independent of lexical declaration order.
fn call_order(s: &Solution) -> Vec<usize> {
    let mut seen = crate::bitset::BitSet::new(s.solved.len());
    let mut work = vec![s.entry];
    let mut order = Vec::new();
    while let Some(index) = work.pop() {
        if !seen.insert(index) { continue }
        let Some(body) = &s.solved[index] else { continue };
        order.push(body.source as usize);
        for row in body.before.iter().flatten() {
            if let Some(Effect::Direct(target)) = row.effect {
                work.push(target as usize);
            }
        }
    }
    order
}

fn observe(
    stage: &Abstract, owners: &mut [Owner], source: u32, at: Point, ins: WideInstruction, op: Option<Row>,
) {
    let locals = &mut owners[source as usize].slots;
    match op {
        Some(Row::LoadEnvLocal { slot, .. } | Row::LoadLocalPlain { slot, .. }) => locals.entry(slot).or_default().locals.push(at),
        Some(Row::StoreEnvLocal { slot, .. }) => {
            let uses = locals.entry(slot).or_default();
            uses.rejected |= uses.store.replace(at).is_some();
        }
        Some(Row::LoadCapture { slot, depth, .. } | Row::StoreCapture { slot, depth, .. }) => {
            if let Some(owner) = stage.capture_owner(source, depth) {
                let uses = owners[owner as usize].slots.entry(slot).or_default();
                uses.captures.push(at);
                uses.rejected |= matches!(op, Some(Row::StoreCapture { .. }));
            }
        }
        _ => {
            for slot in ins.addressed_local_slots() {
                locals.entry(slot).or_default().rejected = true;
            }
        }
    }
}

impl Owner {
    fn resolve(
        mut self, owner: u32, stage: &mut Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>, s: &mut Solution,
    ) {
        let function = program.function(owner as usize);
        if function.rest || function.arguments_slot.is_some() || !function.handlers.is_empty() {
            return;
        }
        for (&slot, uses) in self.slots.range(function.params..) {
            if !uses.rejected && !uses.locals.is_empty() && !uses.captures.is_empty() {
                uses.shared_local(owner, slot, stage, program, ctx, s);
            }
        }
        let homes = unfold::parameter_homes(function);
        if homes.len() == usize::from(function.params) {
            return;
        }
        let mut promoted = homes.iter().peekable();
        for slot in 0..function.params {
            if promoted.next_if(|&&(p, _)| p == slot).is_some()
                || stage.parameter_constant(owner, slot).is_some()
            {
                continue;
            }
            let Some(value) = stage.captured_parameter(owner, slot) else { continue };
            // Absence is a proof only after collecting local and descendant
            // accesses across the entire closed solve. Rejected uses (including
            // writes) must never be confused with an absent binding.
            let Some(uses) = self.slots.remove(&slot) else {
                if !function.kind.is_async() && !function.kind.is_generator() {
                    stage.bindings_mut().homes.insert((owner, slot), ParameterHome::Unused);
                }
                continue;
            };
            if uses.rejected || uses.store.is_some() { continue }
            let parameter = Parameter { owner, slot, value };
            // A read-only binding can use the same proven cell whether
            // its reader is local or nested. Prefer a private register.
            let home = if uses.captures.is_empty() {
                parameter.register(stage, program, ctx, s, &uses)
            } else {
                None
            }.or_else(|| parameter.cell(stage, program, ctx, s, uses, &self.calls));
            if let Some(home) = home {
                stage.bindings_mut().homes.insert((owner, slot), home);
            }
        }
    }
}

impl Uses {
    /// A single entry-block definition dominates all direct reads and
    /// synchronous callback invocations. The same binding can then be
    /// lent to a callee until this activation returns.
    fn shared_local(
        &self, owner: u32, local: u16, stage: &mut Abstract, program: &ResidualProgram,
        ctx: DecodeContext<'_>, s: &mut Solution,
    ) -> Option<()> {
        let (index, at) = self.store?;
        let source = s.bodies[owner as usize].as_ref()?;
        if source.blocks.block_of[at] != 0 || source.blocks.targets.iter().any(|edges| edges.contains(&0))
            || self.locals.iter().any(|&(id, pc)| id != index || pc <= at)
        {
            return None;
        }
        let row = s.solved[index].as_ref()?.before[at].as_ref()?;
        let Row::StoreEnvLocal { source: input, .. } = Row::decode(source.code[at], ctx)? else { return None };
        let value = row.slots[input.index()];
        if row.effect.is_some() || rep_of_slot(stage, value).ok()?? != ClosedRep::Word {
            return None;
        }
        let site = views::single(stage, value)?;
        if stage.objects.released.contains(site as usize) { return None }
        let scope = extent::Scope { stage, program, ctx, solution: s };
        scope.confined(index, &self.captures, Some(at))?;
        self.check_reads(ctx, s)?;
        let slot = stage.binding_address(Binding::Slot { owner, slot: local })?;
        self.install(s, slot, value, [(index, at)]);
        stage.bindings_mut().homes.insert((owner, local), ParameterHome::Cell(slot));
        Some(())
    }

    fn check_reads(&self, ctx: DecodeContext<'_>, s: &Solution) -> Option<()> {
        for &(index, at) in self.locals.iter().chain(&self.captures) {
            let body = s.solved[index].as_ref()?;
            let ins = s.bodies[body.source as usize].as_ref()?.code[at];
            if !matches!(Row::decode(ins, ctx)?, Row::LoadEnvLocal { .. } | Row::LoadLocalPlain { .. } | Row::LoadCapture { .. })
                || !matches!(body.before[at].as_ref()?.effect, None | Some(Effect::Environment { write: false, .. }))
            {
                return None;
            }
        }
        Some(())
    }

    fn install(&self, s: &mut Solution, slot: u16, value: Slot, stores: impl IntoIterator<Item = Point>) {
        let loads = self.locals.iter().chain(&self.captures).copied();
        for ((index, at), write) in stores.into_iter().map(|p| (p, true)).chain(loads.map(|p| (p, false))) {
            let row = s.solved[index].as_mut().unwrap().before[at].as_mut().unwrap();
            row.effect = Some(Effect::Environment { slot, value, write });
        }
    }
}

impl Parameter {
    /// Keep a parameter in a register until the last read in the entry
    /// block. A load already in its home vanishes; other reads become moves.
    fn register(
        &self, stage: &Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>,
        s: &mut Solution, uses: &Uses,
    ) -> Option<ParameterHome> {
        let &(index, end) = uses.locals.last()?;
        let source = s.bodies[self.owner as usize].as_ref()?;
        let body = s.solved[index].as_mut()?;
        if !matches!(rep_of_slot(stage, self.value).ok()??, ClosedRep::Int32 | ClosedRep::Float64 | ClosedRep::Byte | ClosedRep::Word)
            || source.blocks.targets.iter().any(|edges| edges.contains(&0))
            || source.blocks.block_of[end] != 0
        {
            return None;
        }
        let reads = uses.locals.iter().map(|&(i, pc)| {
            // A private lexical read can already carry a cell address.
            // No capture or write observes that cell on this path.
            if index != i || source.code[pc].returns_from_frame()
                || !matches!(body.before[pc].as_ref()?.effect,
                    None | Some(Effect::Environment { write: false, .. }))
            {
                return None;
            }
            match Row::decode(source.code[pc], ctx)? {
                Row::LoadEnvLocal { destination, .. } | Row::LoadLocalPlain { destination, .. } => Some((pc, destination)),
                _ => None,
            }
        }).collect::<Option<Vec<_>>>()?;
        let home = self.home(stage, program, source, body, *reads.last()?)?;
        for row in body.before[..=end].iter_mut().flatten() {
            row.slots[home.index()] = self.value;
        }
        for (pc, destination) in reads {
            let effect = if destination == home { Effect::Virtual } else { Effect::Alias(home) };
            body.before[pc].as_mut()?.effect = Some(effect);
        }
        Some(ParameterHome::Register(home))
    }

    fn home(
        &self, stage: &Abstract, program: &ResidualProgram, source: &super::Body<'_>,
        body: &Solved, (end, dest): (usize, Register),
    ) -> Option<Register> {
        let function = program.function(self.owner as usize);
        if u32::from(function.registers) > RegisterSet::BITS { return None }
        let mut busy = RegisterSet::default();
        for &ins in &source.code[..end] {
            let (r, w) = transfer(ins, program, &program.field_sites, &program.superinstructions);
            busy |= r | w;
        }
        if let Some(reg) = function.undefined_register { busy.insert(reg.index()); }
        for (_, reg) in unfold::parameter_homes(function) { busy.insert(reg.index()); }
        for p in 0..function.params {
            if let Some(ParameterHome::Register(reg)) = stage.bindings().homes.get(&(self.owner, p)) {
                busy.insert(reg.index());
            }
        }
        if !busy.contains(dest.index()) { return Some(dest) }
        // A dead register alone need not have storage for this value.
        // Borrow only a home with a reachable definition of the same
        // representation, after the argument's last read.
        let rep = rep_of_slot(stage, self.value).ok()??;
        source.code.iter().copied().enumerate().skip(end + 1).find_map(|(pc, ins)| {
            let reg = ins.defined_register()?;
            if busy.contains(reg.index()) || ins.returns_from_frame() {
                return None;
            }
            body.before[pc].as_ref()?;
            let result = body.normal_result(pc, ins, reg)?;
            (rep_of_slot(stage, result).ok()?? == rep && source.dead_at(program, self.owner, end, reg))
                .then_some(reg)
        })
    }

    /// A root allocation has one identity. Repeated activations instead
    /// need a synchronous call path for every captured read.
    fn check_extent(
        &self, stage: &Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>,
        s: &Solution, uses: &Uses, calls: &[Point],
    ) -> Option<()> {
        let site = views::single(stage, self.value)?;
        let Position::Allocation(owner, pc) = stage.sites[site as usize].0 else { return None };
        if stage.entry_edge((owner, pc)).is_none() {
            let &[(caller, at)] = calls else { return None };
            let Effect::Direct(id) = s.solved[caller].as_ref()?.before[at].as_ref()?.effect? else { return None };
            if !stage.allocated_per_activation(owner, pc) { return None }
            let scope = extent::Scope { stage, program, ctx, solution: s };
            scope.confined(id as usize, &uses.captures, None)?;
        }
        if stage.objects.released.contains(site as usize) {
            return None;
        }
        uses.check_reads(ctx, s)
    }

    /// Reuse the incoming cell on a proven forwarding edge. Otherwise
    /// preserve each original argument copy and install its value there.
    fn cell(
        &self, stage: &mut Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>,
        s: &mut Solution, uses: Uses, calls: &[Point],
    ) -> Option<ParameterHome> {
        self.check_extent(stage, program, ctx, s, &uses, calls)?;
        let copies = calls.iter().map(|&(index, pc)| {
            let body = s.solved[index].as_ref()?;
            let code = &s.bodies[body.source as usize].as_ref()?.code;
            self.supply(stage, program, ctx, body, code, (index, pc))
        }).collect::<Option<Vec<_>>>()?;
        let binding = Binding::Slot { owner: self.owner, slot: self.slot };
        let (slot, copies) = match copies.as_slice() {
            [Supply::Borrow(slot)] => (*slot, Vec::new()),
            _ => (stage.binding_address(binding)?, copies.into_iter().map(|s| match s {
                Supply::Copy(point) => Some(point),
                Supply::Borrow(_) => None,
            }).collect::<Option<Vec<_>>>()?),
        };
        uses.install(s, slot, self.value, copies);
        Some(ParameterHome::Cell(slot))
    }

    /// A packed final argument has the same register provenance as an
    /// ordinary call once the row has proved and applied its window.
    fn supply(
        &self, stage: &Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>, body: &Solved,
        code: &[WideInstruction], (index, pc): Point,
    ) -> Option<Supply> {
        let before = body.before[pc].as_ref()?;
        let op = Row::decode(code[pc], ctx)?.project_with(before.arguments, before.effect);
        let Row::Call(CallOperation::Site(call)) = op else { return None };
        if call.forwards || call.constructs() {
            return None;
        }
        let arg = call.arguments.registers(&program.method_arguments).nth(self.slot as usize)?;
        let site = views::single(stage, self.value)?;
        if views::single(stage, before.slots[arg.index()])? != site { return None }
        let at = extent::writer(program, body, code, pc, arg)?;
        let row = body.before[at].as_ref()?;
        match (Row::decode(code[at], ctx)?, row.effect) {
            (Row::Move { destination, source }, None)
                if destination == arg && views::single(stage, row.slots[source.index()])? == site =>
                Some(Supply::Copy((index, at))),
            (Row::LoadEnvLocal { slot: local, destination }, Some(Effect::Environment { slot, write: false, .. }))
                if destination == arg && matches!(stage.bindings().homes.get(&(body.source, local)),
                    Some(ParameterHome::Cell(_))) => Some(Supply::Borrow(slot)),
            _ => None,
        }
    }
}
