//! A fresh, uniformly filled sequence has no observable identity if all
//! its uses are local element operations. A sole terminal call may transfer
//! this ownership before the first access, including the initial contents.
use super::prepared::isolated;
use super::{
    Abstract, Body, DecodeContext, Effect, ResidualProgram, Slot, Solved, Type, views::single,
};
use crate::ValueType;
use crate::bytecode::{Op, Register, WideInstruction};
use crate::compile::liveness::{RegisterSet, transfer};
use crate::staged::Operation;
use crate::staged::abstract_flow::coverage::{Uniform, uniform};
use crate::staged::abstract_frame::Snapshot;
use crate::staged::abstract_objects::{ELEMENTS, ViewAccess};
use crate::staged::abstract_stage::Site;
use crate::staged::lifetime::{Placed, plans};
use crate::typed_ir::IntRange;

type Bodies = [Option<Box<Body<'static>>>];
type Row = Operation<(), ()>;

struct Sequence<'a> {
    sources: &'a Bodies,
    site: Site,
    creator: usize,
    start: usize,
    fill: Uniform,
}

#[derive(Default)]
struct Uses {
    edits: Vec<(usize, usize, Effect)>,
    consumer: Option<usize>,
    transfer: Option<usize>,
}

#[cold]
pub(super) fn scalarize(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    sources: &Bodies,
    solved: &mut [Option<Solved>],
) {
    if stage.escaped() {
        return;
    }
    // Prove containment once, before any sequence edits erase uses.
    let mut placements = None;
    for site in 0..stage.sites.len() as Site {
        if !stage.objects.lengths.contains_key(&site) {
            continue;
        }
        let Some(elements) = stage.objects.cells.get(&(site, ELEMENTS)) else {
            continue;
        };
        if elements.ty != Type::language(ValueType::Boolean) {
            continue;
        }
        let pool = placements.get_or_insert_with(|| plans(None, stage, solved, &|_, _| false));
        let local = &pool[site as usize];
        let Some(seq) = candidate(stage, program, context, sources, solved, local) else {
            continue;
        };
        if let Some(uses) = seq.check(stage, program, solved) {
            uses.apply(solved);
            stage.objects.virtual_views.insert_growing(site as usize);
        }
    }
}

#[cold]
fn unique_owner(solved: &[Option<Solved>], owner: u32) -> Option<usize> {
    let mut bodies = solved
        .iter()
        .enumerate()
        .filter(|(_, b)| b.as_ref().is_some_and(|b| b.source == owner));
    let (creator, _) = bodies.next()?;
    bodies.next().is_none().then_some(creator)
}

#[cold]
fn candidate<'a>(
    stage: &Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    sources: &'a Bodies,
    solved: &[Option<Solved>],
    local: &Placed,
) -> Option<Sequence<'a>> {
    // An entry allocation can be static even when its identity is never
    // observed. Both placements still require the full use and handoff proof.
    if !matches!(local, Placed::Region(_) | Placed::Static(_)) {
        return None;
    }
    let site = local.site();
    let (owner, pc) = local.origin()?;
    let creator = unique_owner(solved, owner)?;
    let start = pc as usize;
    let function = program.function(owner as usize);
    let source = sources.get(owner as usize)?.as_ref()?;
    let fill = uniform(&source.code, start, context)?;
    if stage.dense_at(site)? != fill.length
        || !function.handlers.is_empty()
        || !isolated(source, start, fill.end)
    {
        return None;
    }
    Some(Sequence {
        sources,
        site,
        creator,
        start,
        fill,
    })
}

impl Sequence<'_> {
    fn check(
        &self,
        stage: &Abstract,
        program: &ResidualProgram,
        solved: &[Option<Solved>],
    ) -> Option<Uses> {
        let mut uses = Uses::default();
        for (index, body) in solved.iter().enumerate() {
            let Some(body) = body else { continue };
            let scan = Scan {
                stage,
                program,
                index,
                body,
                seq: self,
                source: self.sources.get(body.source as usize)?.as_ref()?,
            };
            scan.visit(&mut uses)?;
        }
        self.place(stage, program, solved, uses)
    }

    /// Once the stores disappear every trip defines the same constants.
    /// Only the control window and visible counter can tell trips apart.
    #[cold]
    fn elide_repetition(
        &self,
        program: &ResidualProgram,
        solved: &[Option<Solved>],
        uses: &mut Uses,
    ) {
        let Some(body) = &solved[self.creator] else {
            return;
        };
        let f = program.function(body.source as usize);
        let pc = self.fill.end - 1;
        use crate::staged::counted_loop::{CountedLoop, LoopPhase};
        let Some(edge) = CountedLoop::decode(f.instruction_at(pc)) else {
            return;
        };
        let LoopPhase::Step { register } = edge.phase else {
            return;
        };
        let Some(source) = &self.sources[body.source as usize] else {
            return;
        };
        let mut changed = edge.window.registers().into_iter().chain([register]);
        if changed.all(|r| source.dead_at(program, body.source, self.fill.end, r)) {
            uses.edits.push((self.creator, pc, Effect::Virtual));
        }
    }

    fn place(
        &self,
        stage: &Abstract,
        program: &ResidualProgram,
        solved: &[Option<Solved>],
        mut uses: Uses,
    ) -> Option<Uses> {
        let consumer = uses.consumer?;
        if consumer != uses.transfer.unwrap_or(self.creator) {
            return None;
        }
        // The record itself has no remaining observers. Initialize
        // its backing with the consuming activation's first scalar.
        let pc = if consumer == self.creator {
            self.start + 1
        } else {
            0
        };
        let body = solved.get(consumer)?.as_ref()?;
        let function = program.function(body.source as usize);
        if function.instruction_at(pc).op() != Op::LoadConst
            || body.before[pc].as_ref()?.effect.is_some()
            || !stage.allocated_per_activation(body.source, pc as u32)
        {
            return None;
        }
        uses.edits.push((self.creator, self.start, Effect::Virtual));
        self.elide_repetition(program, solved, &mut uses);
        let bytes = self.fill.length.div_ceil(u8::BITS);
        uses.edits.push((
            consumer,
            pc,
            Effect::LocalBytes {
                backing: self.site,
                bytes,
            },
        ));
        Some(uses)
    }
}

struct Scan<'a> {
    stage: &'a Abstract,
    program: &'a ResidualProgram,
    index: usize,
    body: &'a Solved,
    seq: &'a Sequence<'a>,
    source: &'a Body<'static>,
}

impl Scan<'_> {
    fn mentions(&self, slot: Slot) -> bool {
        self.stage
            .reachable_sites(slot.value)
            .contains(&self.seq.site)
    }

    fn visit(&self, uses: &mut Uses) -> Option<()> {
        let function = self.program.function(self.body.source as usize);
        if u32::from(function.registers) > RegisterSet::BITS {
            return None;
        }
        for (pc, &instruction) in self.source.code.iter().enumerate() {
            let Some(row) = &self.body.before[pc] else {
                continue;
            };
            let (reads, _) = transfer(
                instruction,
                self.program,
                &self.program.field_sites,
                &self.program.superinstructions,
            );
            for r in reads.members() {
                let Some(&slot) = row.slots.get(r) else {
                    continue;
                };
                if !self.mentions(slot) {
                    continue;
                }
                if single(self.stage, slot)? != self.seq.site {
                    return None;
                }
                self.accept(uses, pc, instruction, row, Register::from_raw(r.try_into().ok()?))?;
            }
        }
        Some(())
    }

    fn handoff(&self, uses: &mut Uses, pc: usize, target: usize) -> Option<()> {
        let blocks = &self.source.blocks;
        if self.index != self.seq.creator
            || target == self.index
            || pc + 1 != self.body.before.len()
            || !blocks.targets[blocks.block_of[pc]].is_empty()
            || uses.transfer.is_some()
        {
            return None;
        }
        uses.transfer = Some(target);
        Some(())
    }

    fn accept(
        &self,
        uses: &mut Uses,
        pc: usize,
        ins: WideInstruction,
        row: &Snapshot,
        reg: Register,
    ) -> Option<()> {
        if let Some(Effect::Direct(target)) = row.effect {
            return self.handoff(uses, pc, target as usize);
        }
        if row.returned.is_some() {
            return None;
        }
        let effect = if row.effect.is_none() && ins.op() == Op::Move && ins.register_b() == reg {
            Effect::Virtual
        } else {
            self.element(uses, pc, Row::decode_element(ins)?, row, reg)?
        };
        uses.edits.push((self.index, pc, effect));
        Some(())
    }

    fn element(
        &self,
        uses: &mut Uses,
        pc: usize,
        op: Row,
        row: &Snapshot,
        reg: Register,
    ) -> Option<Effect> {
        // Consume the solver's proof for this access, including its key origin.
        let Some(Effect::Element { bounded: true, write, .. }) = row.effect else {
            return None;
        };
        match (op, write) {
            (Row::ElementWrite { base, .. }, Some(value))
                if base == reg && value.ty == Type::language(ValueType::Boolean) => {}
            (Row::ElementRead { base, key, destination }, None) if base == reg => {
                key.register_index()?;
                self.predicate(uses, pc + 1, destination)?;
            }
            _ => return None,
        }
        self.access(uses, pc, write.is_some())
    }

    fn access(&self, uses: &mut Uses, pc: usize, write: bool) -> Option<Effect> {
        if self.index == self.seq.creator && pc < self.seq.fill.end && write {
            return Some(Effect::Virtual);
        }
        if *uses.consumer.get_or_insert(self.index) != self.index {
            return None;
        }
        let fill = &self.seq.fill;
        Some(Effect::LocalElement(ViewAccess::packed(
            self.seq.site,
            fill.length,
            fill.initial,
            write,
        )))
    }

    fn predicate(&self, uses: &mut Uses, pc: usize, dst: Register) -> Option<()> {
        let f = self.program.function(self.body.source as usize);
        let row = self.body.before.get(pc)?.as_ref()?;
        let Row::JumpIf { register, .. } = Row::decode(f.instruction_at(pc), DecodeContext::EMPTY)?
        else {
            return None;
        };
        if register != dst
            || self.body.leaders.contains(pc)
            || row.effect.is_some()
            || row.slots[(dst).index()].ty != Type::language(ValueType::Boolean)
        {
            return None;
        }
        let blocks = &self.source.blocks;
        for &next in &blocks.targets[blocks.block_of[pc]] {
            if !self.source.dead_at(
                self.program,
                self.body.source,
                blocks.ranges[next].start,
                dst,
            ) {
                return None;
            }
        }
        uses.edits.push((self.index, pc, Effect::Predicate(dst)));
        Some(())
    }
}

impl Uses {
    fn apply(self, solved: &mut [Option<Solved>]) {
        for (index, pc, effect) in self.edits {
            let body = solved[index].as_mut().unwrap();
            if let Effect::Predicate(dst) = effect {
                body.before[pc].as_mut().unwrap().slots[(dst).index()] =
                    Slot::of_ints(IntRange { min: 0, max: 1 });
            }
            body.before[pc].as_mut().unwrap().effect = Some(effect);
        }
    }
}
