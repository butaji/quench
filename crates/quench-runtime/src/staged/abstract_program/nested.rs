//! Compose an own record read with an exact scalar read. Only the
//! intermediate identity disappears. The producer has its own effect proof.
use super::{Abstract, Atom, Body, Effect, Readers, ResidualProgram, Slot, Solution, Solved, views};
use crate::bytecode::{FieldLookup, Op};
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_host::numbers::exact_number;
use crate::staged::abstract_keys::ANY_KEY;
use crate::staged::abstract_stage::Site;

const READ_PAIR: usize = 2;

struct Own {
    site: Site,
    atom: Atom,
    cell: Slot,
}

impl Own {
    fn read(stage: &Abstract, row: &Snapshot, known: Option<Slot>) -> Option<Self> {
        let Effect::Field { base, atom, access: Access::Read(..) } = row.effect? else { return None };
        let receiver = known.unwrap_or(base);
        let site = views::single(stage, receiver)?;
        if stage.sites(base.value) != [site] { return None }
        let objects = &stage.objects;
        if objects.released.contains(site as usize) || !stage.data_field(site, atom)
            || objects.cells.contains_key(&(site, ANY_KEY)) { return None }
        if !objects.definite.contains(&(site, atom)) && !stage.has_field(receiver.value, atom) {
            return None;
        }
        let cell = *objects.cells.get(&(site, atom))?;
        Some(Self { site, atom, cell })
    }
}

/// Both a literal initializer and a constructor store can supply the
/// child. Commit only after proving the entire path and its last use.
pub(super) fn consume(
    stage: &Abstract, readers: &mut Readers, (program, source): (&ResidualProgram, &Body<'_>),
    body: &mut Solved, (index, pc): (usize, usize), child: Slot,
) -> Option<()> {
    let site = views::single(stage, child)?;
    let first = source.code[pc];
    let second = *source.code.get(pc + 1)?;
    if first.op() != Op::GetField || second.op() != Op::GetField || body.leaders.contains(pc + 1) {
        return None;
    }
    let reg = first.defined_register()?;
    let FieldLookup::Atom { base, .. } = second.field_lookup()? else { return None };
    if base.register_index()? != reg || !source.dead_at(program, body.source, pc + READ_PAIR, reg) {
        return None;
    }
    let leaf = Own::read(stage, body.before[pc + 1].as_ref()?, Some(child))?;
    let result = body.normal_result(pc + 1, second, second.defined_register()?)?;
    let value = exact_number(leaf.cell)?;
    if leaf.site != site || exact_number(result)? != value { return None }
    let row = body.before[pc + 1].as_mut()?;
    row.effect = Some(Effect::Constant(value));
    row.slots[reg.index()] = Slot::UNSET;
    readers.retire_read(leaf.site, leaf.atom, (index, pc + 1));
    Some(())
}

#[cold]
pub(super) fn fold(stage: &Abstract, program: &ResidualProgram, solution: &mut Solution) {
    for (index, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        initial_reads(stage, program, source, body, index, &mut solution.readers, &solution.fresh);
        stored_reads(stage, program, source, body, index, &mut solution.readers);
    }
}

fn stored_reads(
    stage: &Abstract, program: &ResidualProgram, source: &Body<'_>, body: &mut Solved,
    index: usize, readers: &mut Readers,
) {
    let mut reaching = super::Reaching::default();
    for (pc, &ins) in source.code.iter().enumerate() {
        if reaching.pending() && !super::prepared::linear(program, source, body, pc) { reaching = super::Reaching::default(); }
        let Some(row) = body.before[pc].as_ref() else {
            reaching = super::Reaching::default();
            continue;
        };
        let stored = reaching.step(stage, pc, ins, row);
        if ins.op() != Op::GetField { continue }
        let Some((parent, write)) = origin(stage, body, pc, stored.map(|(s, _)| s)) else { continue };
        replace(stage, readers, (program, source), body, (index, pc), parent, write);
    }
}

fn replace(
    stage: &Abstract, readers: &mut Readers, pair: (&ResidualProgram, &Body<'_>), body: &mut Solved,
    at: (usize, usize), parent: Own, write: Option<usize>,
) {
    let effect = if let Some(value) = write.and_then(|_| super::fresh::exact_int(parent.cell)) {
        Effect::Constant(value)
    } else {
        if consume(stage, readers, pair, body, at, parent.cell).is_none() { return }
        Effect::Virtual
    };
    body.before[at.1].as_mut().unwrap().effect = Some(effect);
    readers.retire_read(parent.site, parent.atom, at);
    if let Some(write) = write && readers.observers(parent.site, parent.atom).next().is_none() {
        body.before[write].as_mut().unwrap().effect = Some(Effect::Virtual);
    }
}

fn origin(
    stage: &Abstract, body: &Solved, pc: usize, store: Option<super::reaching::Store>,
) -> Option<(Own, Option<usize>)> {
    if let Some(s) = store {
        return Some((Own { site: s.site, atom: s.atom, cell: s.value }, Some(s.pc)));
    }
    let parent = Own::read(stage, body.before[pc].as_ref()?, None)?;
    stage.private_literal(parent.site)?;
    (!stage.objects.modified.contains(parent.site as usize)).then_some((parent, None))
}

/// The interpreter has already evaluated the initial read. Keep its
/// scalar for live users or discard a guard input consumed by a known edge.
#[cold]
fn initial_reads(
    stage: &Abstract, program: &ResidualProgram, source: &Body<'_>, body: &mut Solved,
    index: usize, readers: &mut Readers, fresh: &[Option<super::fresh::Fresh>],
) {
    for (at, pair) in source.code.windows(READ_PAIR).enumerate() {
        let pc = at + 1;
        if pair[1].op() != Op::GetField || body.leaders.contains(pc) { continue }
        let Some(read) = super::fresh::Initial::prove(stage, fresh, body.source, at, [pair[0], pair[1]], &body.before[at..=pc]) else { continue };
        let (site, atom) = (read.site, read.atom);
        if super::reaching::Store::private_field(stage, site, atom).is_none() { continue }
        let Some(effect) = initial_effect(program, source, body, pc, read) else { continue };
        body.before[pc].as_mut().unwrap().effect = Some(effect);
        readers.retire_lookup(stage, site, atom, (index, pc));
    }
}

fn initial_effect(
    program: &ResidualProgram, source: &Body<'_>, body: &Solved, pc: usize, read: super::fresh::Initial,
) -> Option<Effect> {
    let dst = read.dst;
    let result = body.normal_result(pc, source.code[pc], dst)?;
    if read.slot.ty != super::Type::UNDEFINED {
        let value = super::fresh::exact_int(read.slot)?;
        return (super::fresh::exact_int(result)? == value).then_some(Effect::Constant(value));
    }
    let guard = pc + 1;
    (result.ty == super::Type::UNDEFINED && source.code.get(guard)?.op() == Op::JumpBinaryFalse
        && !body.leaders.contains(guard)
        && matches!(body.before[guard].as_ref()?.effect, Some(Effect::Branch(false)))
        && source.dead_at(program, body.source, guard + 1, dst)).then_some(Effect::Virtual)
}
