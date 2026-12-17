//! Scalar replacement after convergence. The consuming rows decide whether
//! the payload suffices. Keep the original facts until every use agrees.
use super::{Abstract, AbstractFrame, Effect, Slot, Solved, Type};
use crate::staged::abstract_frame::Snapshot;
use crate::staged::program_set::ProgramSet;
use crate::staged::solved_fold::{RowAt, fold_forward};
use crate::{ResidualProgram, bytecode::WideInstruction};
use quench_rows::RowRef;
use quench_rows::interpret::{M, Semantics};

impl AbstractFrame {
    pub(in crate::staged) fn time_copy(&mut self, stage: &Abstract, slot: Slot) {
        if slot.ty == Type::language(crate::ValueType::Object) && stage.dates(slot) {
            self.effect = Some(Effect::TimeValue);
        }
    }
}

#[cold]
pub(super) fn time_values(stage: &Abstract, set: &ProgramSet<'_>, solved: &mut [Option<Solved>]) {
    if !stage.has_date_sites() || !fold_forward(set, solved, &Admits { stage }, true) {
        return;
    }
    for body in solved.iter_mut().flatten() {
        for row in body.before.iter_mut().flatten() {
            replace_row(stage, row);
            if let Some(after) = row.returned.as_deref_mut() {
                replace_row(stage, after);
            }
        }
        replace(stage, &mut body.returned);
    }
}

/// Whether every reached row admits the time values' replacement (`admits`), as the state of a fold over the rows.
struct Admits<'s> {
    stage: &'s Abstract,
}

impl<'s> Semantics for Admits<'s> {
    type State = bool;
    type Event = RowAt<'s>;

    fn step(&self, _: RowRef, admitted: bool, at: RowAt<'s>) -> M<bool> {
        M::pure(admitted && admits(self.stage, at.instruction, at.before))
    }
}

#[cold]
fn replace_row(stage: &Abstract, row: &mut Snapshot) {
    if matches!(row.effect, Some(Effect::TimeRecord(_))) {
        row.effect = Some(Effect::Clock);
    }
    for at in 0..row.slots.len() {
        if stage.dates(row.slots[at]) {
            row.slots[at] = Slot::of_type(Type::NUMBER);
        }
    }
    replace(stage, &mut row.this);
}

fn replace(stage: &Abstract, slot: &mut Slot) {
    if stage.dates(*slot) {
        *slot = Slot::of_type(Type::NUMBER);
    }
}

/// Even a join that lost the precise identity can still observe the record.
/// Recheck escape after convergence, including later writes through aliases.
#[cold]
fn admits(stage: &Abstract, instruction: WideInstruction, row: &Snapshot) -> bool {
    if let Some(Effect::TimeRecord(record)) = row.effect
        && !stage.dates(record)
    {
        return false;
    }
    let (instruction, _) = instruction.split_return();
    let reads = crate::bytecode::unfold::read_registers(instruction).unwrap_or_else(|named| named);
    reads.iter().all(|&register| {
        let Some(&slot) = row.slots.get(register.index()) else {
            return false;
        };
        let time = stage.reachable_sites(slot.value).iter().any(|&site| {
            stage.objects.definite(site, crate::staged::abstract_objects::TIME_VALUE)
        });
        !time || (matches!(row.effect, Some(Effect::TimeValue)) && stage.dates(slot))
    })
}

/// Argument evaluation has already run. The primary result is the only
/// remaining use once every observation of the extra channel folded.
#[cold]
pub(super) fn return_windows(solved: &mut [Option<Solved>]) {
    for body in solved.iter_mut().flatten() {
        for row in body.before.iter_mut().flatten() {
            if let Some(Effect::ReturnWindow { primary, .. }) = row.effect {
                row.effect = Some(Effect::Alias(primary));
            }
        }
    }
}

/// Only a closed bare program without escaping state or outward
/// results has a complete set of observers in the solution.
#[cold]
pub(super) fn unobserved(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: super::DecodeContext<'_>,
    solution: &mut super::Solution,
) {
    if stage.closed() && !stage.escaped()
        && let Some(entry) = &mut solution.solved[solution.entry]
        && let Some(count) = initialized_before_observation(stage, program, context, entry)
    {
        for row in entry.before[..count].iter_mut().flatten() {
            row.effect = Some(Effect::Virtual);
        }
    }
    let Some(entry) = &solution.solved[solution.entry] else {
        return;
    };
    if stage.bare.is_none()
        || !stage.closed()
        || stage.escaped()
        || program.key_rule != crate::bytecode::KeyRule::TypedValue
        || entry.count != super::Count::Zero
    {
        return;
    }
    unread_stores(context, solution);
    super::observers::discard(stage, program, solution);
    unread_stores(context, solution);
    unused_reads(stage, program, solution);
    super::method::fold(stage, program, context, solution);
    super::nested::fold(stage, program, context, solution);
    // Resolve exact constructor-relative values before register forwarding.
    super::forward::fields(stage, program, context, solution);
    literals(stage, program, context, solution);
    super::observers::discard_private(stage, program, context, solution);
}

/// Resolve the reads before retiring any initializer. Both steps require
/// the same private shape proof, even for a record with no remaining reads.
#[cold]
pub(super) fn literals(stage: &mut Abstract, program: &ResidualProgram, context: crate::staged::DecodeContext<'_>, solution: &mut super::Solution) {
    super::method::discard_unread(stage, program, context, solution);
    literal_reads(stage, solution);
    unread_literals(stage, solution);
    super::payload::discard_unread(stage, program, context, solution);
    discard_initializers(stage, solution);
}

/// Only retire a single cell of the buffer being published. Writes
/// through an existing owner need the child identity proof instead.
/// Range writes still need the sweep proof. Keep all operand producers.
fn discard_initializers(stage: &Abstract, solution: &mut super::Solution) {
    use crate::staged::abstract_objects::ELEMENTS;
    for body in solution.solved.iter_mut().flatten() {
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        for (pc, ins) in source.code.iter().enumerate() {
            if ins.op() != crate::bytecode::Op::SetIndex { continue }
            let Some(site) = super::Store::published_cell(stage, body, &source.code, pc) else { continue };
            if solution.readers.observers(site, ELEMENTS).next().is_none() {
                body.before[pc].as_mut().unwrap().effect = Some(Effect::Virtual);
            }
        }
    }
}

/// Retain the identity and subsequent stores of a private literal. Only
/// the initializer cells disappear, and only when every surviving reader
/// ignores them. A dynamic key subscribes to the whole record.
#[cold]
fn unread_literals(stage: &Abstract, solution: &mut super::Solution) {
    use crate::staged::abstract_objects::Position;
    let mut unused = vec![Vec::new(); solution.solved.len()];
    let live = |body: usize| solution.solved[body].is_some();
    for (index, &(position, _)) in stage.sites.iter().enumerate() {
        let Position::Allocation(owner, pc) = position else {
            continue;
        };
        let id = index as u32;
        let Some(atoms) = stage.private_fields(id) else {
            continue;
        };
        let observed = |key| solution.readers.observers(id, key).any(live);
        if !atoms.iter().copied().any(observed) {
            unused[owner as usize].push((pc as usize, id));
        }
    }
    for (body, literals) in solution.solved.iter_mut().zip(unused) {
        let Some(body) = body else { continue };
        for (pc, id) in literals {
            if let Some(row) = &mut body.before[pc] {
                row.effect.get_or_insert(Effect::EmptyRecord(id));
            }
        }
    }
}

/// A nested Lua local with no readers does not need a residual cell.
/// Leave its producer in place, including any exceptional exit.
#[cold]
fn unread_stores(context: super::DecodeContext<'_>, solution: &mut super::Solution) {
    use crate::staged::{Operation, abstract_bindings::Binding};
    let mut live = super::BitSet::new(solution.solved.len());
    for (index, body) in solution.solved.iter().enumerate() {
        if body.is_some() {
            live.insert(index);
        }
    }
    for body in solution.solved.iter_mut().flatten() {
        let owner = body.source;
        if owner as usize == solution.entry {
            continue;
        }
        let Some(source) = &solution.bodies[owner as usize] else {
            continue;
        };
        for (ins, row) in source.code.iter().zip(&mut body.before) {
            let Some(row) = row else { continue };
            if !matches!(row.effect, Some(Effect::Environment { write: true, .. })) {
                continue;
            }
            let Some(Operation::StoreEnvLocal {
                slot, result: None, ..
            }) = Operation::<(), ()>::decode(*ins, context)
            else {
                continue;
            };
            let cell = super::Location::Binding(Binding::Slot { owner, slot });
            if !solution.readers.observed(cell, &live) && !ins.returns_from_frame() {
                row.effect = Some(Effect::Virtual);
            }
        }
    }
}

/// Keep both edge refinements until the call summaries stabilize.
/// A discarded test can leave a chain of dead temporaries. Stop at
/// the first observable producer or live result. Only plain data reads
/// may disappear, so calls and conversions still run in source order.
#[cold]
pub(super) fn coincident_tests(stage: &mut Abstract, program: &ResidualProgram,
    context: super::DecodeContext<'_>, solution: &mut super::Solution) {
    use crate::bytecode::Op;
    use crate::staged::abstract_frame::Access;
    for (index, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        for (pc, ins) in source.code.iter().enumerate() {
            if ins.op() != Op::JumpBinaryFalse || ins.jump_target() as usize != pc + 1
                || ins.returns_from_frame() || pc + 1 >= source.code.len()
            {
                continue;
            }
            let Some(test) = &mut body.before[pc] else { continue };
            if !matches!(test.effect, None | Some(Effect::Branch(_))) { continue }
            let Some(operation) = crate::staged::Operation::<(), ()>::decode(*ins, context) else { continue };
            if !operation.numeric_test(|operand| {
                if let Some(reg) = operand.register_index() {
                    return Some(test.slots[reg.index()].ty);
                }
                let constant = context.constant(usize::from(operand.constant_index()?))?;
                Some(crate::staged::abstract_frame::constant_word(constant).1)
            }) { continue }
            test.effect = Some(Effect::Virtual);
            for at in (0..pc).rev() {
                let read = source.code[at];
                if read.op() != Op::GetField || read.returns_from_frame() || read.writes_current_this() { break }
                let Some(row) = &mut body.before[at] else { break };
                let Some(Effect::Field { base, atom, access: Access::Read(dst, _) }) = row.effect else { break };
                let Some(site) = super::views::single(stage, base) else { break };
                if !source.dead_at(program, body.source, pc + 1, dst)
                    || !stage.plain_field_read(base, atom) { break }
                row.effect = Some(Effect::Virtual);
                solution.readers.retire_read(site, atom, (index, at));
            }
        }
    }
}

/// A read whose only consumer was an eliminated store no longer keeps
/// its initializer alive. A redirect or an escaping record can invoke code.
#[cold]
fn unused_reads(stage: &Abstract, program: &ResidualProgram, solution: &mut super::Solution) {
    use crate::bytecode::Op;
    const READ_AND_STORE: usize = 2;
    for (index, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = solution.bodies[body.source as usize].as_ref() else {
            continue;
        };
        for (pc, pair) in source.code.windows(READ_AND_STORE).enumerate() {
            if pair[0].op() != Op::GetField || pair[1].op() != Op::StoreEnvLocal {
                continue;
            }
            let Some(Effect::Virtual) = body.before[pc + 1].as_ref().and_then(|r| r.effect) else {
                continue;
            };
            let Some(row) = &mut body.before[pc] else {
                continue;
            };
            let Some(PrivateRead { site, atom, reg, .. }) = PrivateRead::of(stage, row) else {
                continue;
            };
            if !stage.objects.links.contains_key(&site)
                && pair[1].register_a() == reg
                && !pair[0].returns_from_frame()
                && source.dead_at(program, body.source, pc + pair.len(), reg)
            {
                row.effect = Some(Effect::Virtual);
                solution.readers.retire_read(site, atom, (index, pc));
            }
        }
    }
}

/// A lookup on a private literal. Each consumer must rule out delegation
/// before retiring the read.
struct PrivateRead {
    base: Slot,
    site: crate::staged::abstract_stage::Site,
    atom: crate::bytecode::Atom,
    reg: crate::bytecode::Register,
}

impl PrivateRead {
    fn of(stage: &Abstract, row: &Snapshot) -> Option<Self> {
        use crate::staged::abstract_frame::Access;
        let Effect::Field { base, atom, access: Access::Read(reg, _) } = row.effect? else {
            return None;
        };
        let site = super::views::single(stage, base)?;
        stage.private_fields(site)?;
        stage.data_field(site, atom).then_some(Self { base, site, atom, reg })
    }

    /// A nil cell does not shadow an index redirect. Ask the same lookup
    /// that solved the row for its result after all parent writes converged.
    fn initializer(&self, stage: &mut Abstract) -> Option<crate::Value> {
        let key = (self.site, self.atom);
        // A sibling write changes the shape, not this cell. The converged
        // lookup joins all writes to this atom, including unknown keys.
        if !stage.objects.definite(key.0, key.1) {
            return None;
        }
        scalar_value(stage.named_load(self.base, self.atom))
    }
}

/// The same scalar facts suffice for a literal lookup and an own constructor store.
pub(super) fn scalar_value(slot: Slot) -> Option<crate::Value> {
    if slot.ty == Type::UNDEFINED {
        return Some(crate::Value::UNDEFINED);
    }
    crate::staged::abstract_host::numbers::exact_number(slot)
}

/// Consume the converged cell before testing which initializers are still
/// observed. Both named and indexed reads carry the same field proof.
#[cold]
fn literal_reads(stage: &mut Abstract, solution: &mut super::Solution) {
    for (index, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        for (pc, row) in body.before.iter_mut().enumerate() {
            let Some(row) = row else { continue };
            let Some(read) = PrivateRead::of(stage, row) else { continue };
            let Some(value) = read.initializer(stage) else { continue };
            row.effect = Some(Effect::Constant(value));
            solution.readers.retire_read(read.site, read.atom, (index, pc));
        }
    }
}

/// A direct call only transfers the primary result to its destination.
/// Tail forwarding cannot expose the count unless some reachable observer
/// consumes it. Keep the effect match exhaustive so new host rows have to
/// state their demand. Unresolved calls include pack and spread helpers.
#[cold]
pub(super) fn scalar_calls(solved: &[Option<Solved>]) -> bool {
    solved
        .iter()
        .flatten()
        .flat_map(|body| body.before.iter().flatten())
        .filter_map(|row| row.effect)
        .all(scalar_effect)
}

/// Whether an effect is scalar: its row leaves no result count for a caller to observe.
/// Every variant is named in this one match, with no wildcard arm, so a new effect
/// must state its demand here.
fn scalar_effect(effect: Effect) -> bool {
    match effect {
        // A call, or its callee, leaves the callee's result count to be consumed.
        Effect::Call(..) | Effect::Callee(..) | Effect::SuperCall(..) | Effect::PendingCall => false,
        // Each consumes or observes a second result position or an argument window.
        Effect::TakeFirst(..) | Effect::Pack(None) | Effect::Assert { .. } => false,
        // A clock or view record is held until its consumers are checked, not by its count.
        Effect::TimeRecord(..) | Effect::FreshView(..) => false,
        // A raise has no normal result, so no result count is observed.
        Effect::Abrupt(..) => true,
        // Local storage and return windows produce one word, or an alias once `return_windows` runs.
        Effect::LocalBytes { .. } | Effect::LocalElement(..) | Effect::ReturnWindow { .. } => true,
        // A time value or clock transports a single number.
        Effect::TimeValue | Effect::Clock => true,
        // A transient argument array applied to its window, or an allocation held in the abstract store.
        Effect::Pack(Some(..)) | Effect::Virtual => true,
        // Pure operations whose results are one word: constants, numbers, text and predicates.
        Effect::Constant(..) | Effect::Choice(..) | Effect::ParseNumber { .. } | Effect::NumberOr { .. } => true,
        Effect::Math { .. } | Effect::Sum(..) | Effect::Align(..) | Effect::Trips(..) => true,
        Effect::Recognize { .. } | Effect::Predicate(..) | Effect::Branch(..) => true,
        Effect::Literal(..) | Effect::Input(..) | Effect::TextNumber(..) | Effect::Concatenate(..) => true,
        // Known call targets, a `super(...)` answering `this` once, and a line write.
        Effect::Direct(..) | Effect::Super(..) | Effect::SuperError(..) | Effect::Line => true,
        // Aliases and dead-zone markers, with no value window of their own.
        Effect::Alias(..) | Effect::Open(..) => true,
        // Heap reads and writes that name one value.
        Effect::EmptyRecord(..) | Effect::Environment { .. } | Effect::Field { .. } => true,
        Effect::Allocated(..) | Effect::Element { .. } => true,
    }
}

/// At entry, closure creation captures the cell without reading it. Prove
/// that even the longest forward path across the initializer reaches its
/// defining store before guest code can observe the dead-zone marker.
fn initialized_before_observation(
    stage: &Abstract, program: &ResidualProgram, context: super::DecodeContext<'_>, body: &Solved,
) -> Option<usize> {
    use crate::bytecode::Op;
    use crate::staged::Operation;
    type Row = Operation<(), ()>;
    // The entry prologue can open several captured cells before creating
    // any closures. Keep the group intact until every cell is initialized.
    let mut pending = smallvec::SmallVec::<[u16; 4]>::new();
    for row in &body.before {
        let Some(Effect::Open(slot)) = row.as_ref().and_then(|r| r.effect) else { break };
        pending.push(slot);
    }
    let count = pending.len();
    if count == 0 { return None }
    let function = program.function(body.source as usize);
    if !function.handlers.is_empty() || function.kind.is_async() || function.kind.is_generator()
        || (0..count).any(|pc| function.instruction_at(pc).returns_from_frame()) { return None }
    let mut furthest = 0;
    for (pc, row) in body.before.iter().enumerate().skip(count) {
        let row = row.as_ref()?;
        let ins = function.instruction_at(pc);
        if ins.returns_from_frame() { return None }
        match (ins.op(), row.effect) {
            (Op::LoadConst | Op::Move | Op::MakeClosure, None)
            | (Op::MakeObject, Some(Effect::EmptyRecord(_)))
            | (Op::MakeObjectLiteral | Op::MakeObject2, None | Some(Effect::EmptyRecord(_)))
            | (Op::GetIndex, Some(Effect::Input(_))) => {}
            (Op::LoadName, None) | (Op::GetField, Some(Effect::Field { .. })) => {
                stage.host_value(body.normal_result(pc, ins, ins.defined_register()?)?)?;
            }
            (Op::Binary, None) => super::quiet::Quiet::numeric(context, ins, row)?,
            (Op::Jump | Op::JumpTrue | Op::JumpFalse, _) => {
                let target = ins.jump_target() as usize;
                if target <= pc { return None }
                furthest = furthest.max(target);
            }
            (Op::StoreEnvLocal | Op::LoadEnvLocal, Some(Effect::Environment { .. })) => {
                match Row::decode(ins, context)? {
                    Row::StoreEnvLocal { slot, initialize: true, .. } => {
                        if let Some(index) = pending.iter().position(|&opened| slot == opened) {
                            if pc < furthest { return None }
                            pending.swap_remove(index);
                            if pending.is_empty() { return Some(count) }
                        }
                    }
                    Row::LoadEnvLocal { slot, .. } if !pending.contains(&slot) => {}
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    None
}

/// The frontend marks a RegExp used exclusively as a string method's
/// first argument. Once the consuming call is a literal, its validated
/// matcher has no runtime identity, even in a versioned caller.
pub(super) fn literal_arguments(
    stage: &Abstract,
    set: &ProgramSet<'_>,
    solved: &mut [Option<Solved>],
) {
    use crate::staged::{Allocation, Invocation, abstract_objects::Position};
    for body in solved.iter_mut().flatten() {
        let (program, _) = set.function(body.source);
        if program.regexp_literal_sites.is_empty() {
            continue;
        }
        let function = set.record(body.source);
        for pc in 0..body.before.len() {
            let Some(row) = &body.before[pc] else {
                continue;
            };
            if !matches!(row.effect, Some(Effect::Literal(_))) {
                continue;
            }
            let Some(call) = Invocation::of(function.instruction_at(pc), set.context(body.source))
            else {
                continue;
            };
            let Some(first) = call.arguments.registers(&program.method_arguments).next() else {
                continue;
            };
            let &[site] = stage.sites(row.slots[first.index()].value) else {
                continue;
            };
            if let (
                Position::Allocation(owner, at),
                Allocation::RegExp {
                    callee: Some(_), ..
                },
            ) = stage.sites[site as usize]
                && owner == body.source
                && let Some(make) = &mut body.before[at as usize]
            {
                make.effect = Some(Effect::Virtual);
            }
        }
    }
}
