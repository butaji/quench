//! A call enters through the solver's parameter homes. Preserve the
//! caller's frame while the callee operates on the same abstract store.
use super::*;
use crate::bytecode::KeyRule;
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_host::HostObject;
use crate::staged::abstract_objects::{Objects, undefined};
use crate::staged::abstract_calls::{Passed, entered};
use crate::staged::abstract_program::{Count, Solution};
use crate::staged::host_rows::HostRow;
use crate::staged::{Allocation, CallOperation, Invocation};
use std::ops::ControlFlow;

/// A register call with no construction, method lookup or forwarding.
pub(super) fn register_call(site: Invocation) -> Option<Register> {
    match (site.callee, site.receiver, site.forwards) {
        (crate::staged::Callee::Register(r), crate::staged::Receiver::Register(_), false) => {
            Some(r)
        }
        _ => None,
    }
}

/// The call site `row` makes under `before`: the row's gathered call, with the arguments `before` proves it passes,
/// specialized to the effect `before` names.
fn specialized_site(row: Row, before: &Snapshot) -> Option<Invocation> {
    let row = match (before.arguments, row.gathered_call()) {
        (Some(arguments), Some((call, destination))) => {
            let (mut site, _) = call.applied(destination)?;
            site.arguments = arguments;
            Row::Call(CallOperation::Site(site))
        }
        _ => row,
    };
    let Row::Call(CallOperation::Site(site)) = row.specialized(before.effect) else {
        return None;
    };
    Some(site)
}

pub(super) struct Execution<'a> {
    pub facts: &'a Abstract,
    pub program: &'a ResidualProgram,
    pub context: DecodeContext<'a>,
    pub solution: &'a Solution,
}

impl Execution<'_> {
    #[cold]
    fn enter(&self, run: &mut Run, target: u32, site: Invocation) -> Option<AbstractFrame> {
        let body = self.solution.solved.get(target as usize)?.as_ref()?;
        let function = self.program.function(body.source as usize);
        if site.forwards
            || !function.handlers.is_empty()
            || function.fixed_parameters() != usize::from(function.params)
            || !matches!(body.count, Count::One | Count::Zero)
        {
            return None;
        }
        let args = site.arguments.registers(&self.program.method_arguments);
        let passed = Passed {
            listed: args.map(|r| run.frame.slot(r)).collect(),
            rest: undefined(),
        };
        let mut frame = entered(
            &mut run.stage,
            (function, body.source),
            (Slot::ANY, &passed),
            |_, _, value| value,
        );
        frame.constants = body.entries.first()?.as_ref()?.constants.clone();
        Some(frame)
    }

    fn call<R: Reduction>(
        &self,
        run: &mut Run,
        ins: WideInstruction,
        before: &Snapshot,
        depth: usize,
        budget: &mut usize,
        words: &mut usize,
    ) -> Option<ControlFlow<Slot>> {
        let target = match before.effect? {
            Effect::Alias(_) => return self.descriptor(run, ins, before).map(ControlFlow::Break),
            Effect::Direct(target) => target,
            _ => return None,
        };
        if depth == 0 {
            return None;
        }
        let Memory::Objects(store) = &mut run.memory else {
            return None;
        };
        store.visited.insert_growing(target as usize);
        let row = Row::decode_projected(ins, self.context, (|| (), ()), true)?;
        let site = specialized_site(row, before)?;
        register_call(site)?;
        let result = self.invoke::<R>(run, target, site, depth, budget, words)?;
        if site.returns || ins.returns_from_frame() {
            return Some(ControlFlow::Break(result));
        }
        *run.frame.slots.get_mut((site.result).index())? = result;
        Some(ControlFlow::Continue(()))
    }

    #[cold]
    fn invoke<R: Reduction>(
        &self,
        run: &mut Run,
        target: u32,
        site: Invocation,
        depth: usize,
        budget: &mut usize,
        words: &mut usize,
    ) -> Option<Slot> {
        let frame = self.enter(run, target, site)?;
        let repeat = repeat::Repeat::prove(self, &run.frame, target as usize, site);
        let mut recording = repeat
            .as_ref()
            .map(|_| repeat::Recording::new(frame.slots.len()));
        let caller = std::mem::replace(&mut run.frame, frame);
        let result = self.evaluate::<R>(
            run,
            target as usize,
            depth - 1,
            budget,
            words,
            recording.as_mut(),
        )?;
        run.frame = caller;
        if let Some(repeat) = repeat {
            repeat.finish::<R>(run, recording?, words)?;
        }
        Some(result)
    }

    fn capture(
        &self,
        run: &mut Run,
        after: &Solved,
        pc: usize,
        destination: Register,
    ) -> Option<Row> {
        let slot = after.before.get(pc + 1)?.as_ref()?.slots[(destination).index()];
        let captured = match self.facts.host_value(slot) {
            Some(
                host @ (HostObject::Globals | HostObject::Operation(_, HostRow::ExactUnary(_))),
            ) => run.stage.host_object(host),
            None if numeric(slot).is_some() => numeric(slot)?,
            None if slot.ty == Type::language(ValueType::Object) => self.table(run, slot)?,
            _ => {
                crate::staged::abstract_program::closure(self.facts, slot)?;
                Slot::of_type(Type::language(ValueType::Function))
            }
        };
        run.frame.slots[(destination).index()] = captured;
        Some(Row::Nop)
    }

    /// Mirror a captured table's shape only. Its values are unknown and
    /// literal stores are forbidden in the private execution.
    fn table(&self, run: &mut Run, slot: Slot) -> Option<Slot> {
        let source = super::super::views::single(self.facts, slot)?;
        let allocation @ Allocation::ObjectLiteral { .. } = self.facts.allocation(source) else {
            return None;
        };
        if self.facts.objects.released.contains(source as usize)
            || self.facts.objects.links.contains_key(&source)
        {
            return None;
        }
        let at = (run.frame.at.0, store::Store::next(&run.stage)?);
        let value = run.stage.allocate(at, allocation);
        let &[site] = run.stage.sites(value) else {
            return None;
        };
        for (atom, _) in self.facts.cells_of(source) {
            run.stage.objects.cells.insert((site, atom), Slot::ANY);
        }
        Some(Slot { value, ty: slot.ty })
    }

    fn descriptor(&self, run: &mut Run, ins: WideInstruction, before: &Snapshot) -> Option<Slot> {
        if !ins.returns_from_frame() {
            return None;
        }
        let site = Invocation::of(ins, self.context)?;
        let callee = before.slots[register_call(site)?.index()];
        let host @ HostObject::Operation(_, HostRow::SetDescriptor { .. }) =
            self.facts.host_value(callee)?
        else {
            return None;
        };
        let args @ [target, _] = run
            .frame
            .arguments(site.arguments, &self.program.method_arguments)?;
        let receiver = super::super::views::single(&run.stage, target)?;
        let Memory::Objects(store) = &run.memory else {
            return None;
        };
        if !store.record(receiver)
            || !matches!(
                run.stage.allocation(receiver),
                Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. }
            )
        {
            return None;
        }
        let set = super::super::ProgramSet::single(self.program, self.context);
        let source = run.frame.at.0;
        let operation = run.stage.host_object(host);
        let (Effect::Alias(_), result) =
            run.frame
                .host_call(&mut run.stage, &set, source, operation, &site, &args)?
        else {
            return None;
        };
        Some(result)
    }

    /// Only the primary value can be consumed by the admitted rows.
    /// A forwarding or returning call could expose the full window.
    fn primary(&self, run: &mut Run, ins: WideInstruction, callee: Slot, row: Row) -> Option<Row> {
        let host @ HostObject::Operation(
            _,
            HostRow::ReturnMultiIfFirstHolds | HostRow::ExactUnary(_),
        ) = self.facts.host_value(callee)?
        else {
            return None;
        };
        let site = Invocation::of(ins, self.context)?;
        register_call(site)?;
        if site.returns {
            return None;
        }
        let first = site
            .arguments
            .registers(&self.program.method_arguments)
            .next()?;
        let set = super::super::ProgramSet::single(self.program, self.context);
        let source = run.frame.at.0;
        let operation = run.stage.host_object(host);
        let primary = run.frame.slot(first);
        let (effect, _) =
            run.frame
                .host_call(&mut run.stage, &set, source, operation, &site, &[primary])?;
        matches!(effect, Effect::Alias(_) | Effect::Constant(_))
            .then(|| row.specialized(Some(effect)))
    }

    /// A single returned value is one ordinary raw store. Multiple
    /// results need a wider window than the scratch frame retains.
    fn append(&self, run: &mut Run, body: &Solved, pc: usize, site: Invocation) -> Option<Row> {
        let source = self.solution.bodies.get(body.source as usize)?.as_ref()?;
        let prev = pc.checked_sub(1)?;
        if site.returns || source.blocks.leaders.contains(pc) {
            return None;
        }
        site.trailing_input(source.code[prev])?;
        let Effect::Direct(index) = body.before[prev].as_ref()?.effect? else {
            return None;
        };
        let count = self.solution.solved.get(index as usize)?.as_ref()?.count;
        let Memory::Objects(store) = &mut run.memory else {
            return None;
        };
        let args @ [target, key, value] = run
            .frame
            .arguments(site.arguments, &self.program.method_arguments)?;
        if count != Count::One {
            return None;
        }
        store.put(&run.stage, args)?;
        run.stage.keyed_store(target, key, value);
        run.frame.slots[(site.result).index()] = undefined();
        Some(Row::Nop)
    }

    fn host(
        &self,
        run: &mut Run,
        ins: WideInstruction,
        (body, pc): (&Solved, usize),
        site: Invocation,
        row: Row,
    ) -> Option<Row> {
        let snapshot = body.before[pc].as_ref()?;
        let callee = match snapshot.effect? {
            Effect::Math { .. } => snapshot.slots[register_call(site)?.index()],
            Effect::Callee(callee) => callee,
            _ => return None,
        };
        match self.facts.host_value(callee)? {
            HostObject::Operation(_, HostRow::AppendTrailing) => self.append(run, body, pc, site),
            _ => self.primary(run, ins, callee, row),
        }
    }

    fn prepare(
        &self,
        run: &mut Run,
        ins: WideInstruction,
        before: (&Solved, usize),
        effect: Option<Effect>,
        row: Row,
    ) -> Option<Row> {
        let (body, pc) = before;
        if ins.returns_from_frame() && !matches!(row, Row::Return { .. }) {
            return None;
        }
        if matches!(run.memory, Memory::Objects(_)) {
            if let Row::LoadName { destination, .. } = row {
                let slot = body.before.get(pc + 1)?.as_ref()?.slots[(destination).index()];
                let HostObject::Operation(
                    _,
                    HostRow::PackTrailingReturns | HostRow::AppendTrailing,
                ) = self.facts.host_value(slot)?
                else {
                    return None;
                };
                return Some(Row::Nop);
            }
            if let Row::LoadCapture { destination, .. } = row {
                return self.capture(run, body, pc, destination);
            }
            if matches!(effect, Some(Effect::Pack(Some(_))))
                && matches!(row, Row::Call(CallOperation::Site(_)))
            {
                return Some(row);
            }
            if let Row::Call(CallOperation::Site(site)) = row {
                return self.host(run, ins, before, site, row);
            }
        }
        run.prepare(&row, effect, pc)?;
        Some(row)
    }

    #[cold]
    pub(super) fn evaluate<R: Reduction>(
        &self,
        run: &mut Run,
        index: usize,
        depth: usize,
        budget: &mut usize,
        words: &mut usize,
        mut recording: Option<&mut repeat::Recording>,
    ) -> Option<Slot> {
        let body = self.solution.solved.get(index)?.as_ref()?;
        let source = self.solution.bodies.get(body.source as usize)?.as_ref()?;
        let mut pc = 0;
        loop {
            *budget = budget.checked_sub(1)?;
            let ins = *source.code.get(pc)?;
            run.frame.at = (body.source, pc as u32);
            let before = body.before[pc].as_ref()?;
            let effect = before.effect;
            if matches!(effect, Some(Effect::Direct(_) | Effect::Alias(_))) {
                if recording.is_some() {
                    return None;
                }
                match self.call::<R>(run, ins, before, depth, budget, words)? {
                    ControlFlow::Break(result) => return Some(result),
                    ControlFlow::Continue(()) => pc += 1,
                }
                continue;
            }
            match self.step(run, ins, (body, pc), effect, recording.as_deref_mut())? {
                ControlFlow::Break(result) => return Some(result),
                ControlFlow::Continue(next) => pc = next,
            }
        }
    }

    fn step(
        &self,
        run: &mut Run,
        ins: WideInstruction,
        before: (&Solved, usize),
        effect: Option<Effect>,
        recording: Option<&mut repeat::Recording>,
    ) -> Option<ControlFlow<Slot, usize>> {
        if ins.returns_no_values() {
            return Some(ControlFlow::Break(undefined()));
        }
        let row = Row::decode_projected(ins, self.context, (|| (), ()), true)?;
        if let Some(trace) = recording {
            trace.observe(run, row, effect)?;
        }
        let row = self.prepare(run, ins, before, effect, row)?;
        let pc = before.1;
        let next = match run.advance(row.specialized(effect), effect)? {
            Some(AbstractControl::Return(r)) => return run.result(r).map(ControlFlow::Break),
            Some(AbstractControl::Jump) => ins.jump_target() as usize,
            Some(AbstractControl::Branch(cond)) if cond.known()? => ins.jump_target() as usize,
            Some(AbstractControl::Branch(_)) | None => pc + 1,
            _ => return None,
        };
        Some(ControlFlow::Continue(
            std::num::NonZeroUsize::new(next)?.get(),
        ))
    }

    #[cold]
    pub(super) fn unique(&self, index: usize, body: &Solved) -> bool {
        let versions = &self.solution.solved[self.program.functions.len()..];
        index == body.source as usize
            && body.count == Count::One
            && self.program.function(index).handlers.is_empty()
            && !versions.iter().flatten().any(|v| v.source == body.source)
    }

    #[cold]
    pub(super) fn start(&self, body: &Solved) -> Option<Run> {
        Run::start(body).or_else(|| self.receiver(body))
    }

    #[cold]
    fn receiver(&self, body: &Solved) -> Option<Run> {
        if self.program.key_rule != KeyRule::TypedValue {
            return None;
        }
        let entry = body.entries.first()?.as_ref()?;
        if entry.slots.get(0)?.ty != Type::language(ValueType::Object) {
            return None;
        }
        let scalar = body.returned.ty.is_subtype(Type::NUMBER)
            || body.returned.ty == Type::language(ValueType::Boolean);
        let candidate = body.before.iter().flatten().any(|row| match row.effect {
            Some(Effect::Field {
                access: Access::Store(_),
                ..
            }) => true,
            Some(Effect::Direct(_)) => scalar,
            _ => false,
        });
        if !candidate {
            return None;
        }
        let mut stage = Abstract::default();
        stage.objects = Objects::of(&super::super::ProgramSet::single(self.program, self.context));
        let mut frame = Run::initial(entry);
        frame.slots[0] = Slot {
            value: stage.allocate((body.source, 0), Allocation::Empty),
            ty: Type::language(ValueType::Object),
        };
        let mut store = store::Store::default();
        store.visited.insert_growing(body.source as usize);
        Some(Run {
            stage,
            frame,
            memory: Memory::Objects(store),
        })
    }
}
