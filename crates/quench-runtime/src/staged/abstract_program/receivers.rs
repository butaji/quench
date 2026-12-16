//! A base constructor that only writes ordinary fields of its fresh receiver
//! has no outside effects. Keep each last definition, including unknown ones.
use super::{Abstract, Atom, Body, Effect, ResidualProgram, Solution, Solved, tails, views};
use crate::bytecode::{Op, Register, WideInstruction};
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_objects::Position;
use crate::staged::abstract_stage::Site;
use super::Slot;

#[derive(PartialEq)]
pub(super) struct Initializer {
    site: Site,
    parent: Site,
    fields: super::fresh::Fields,
    children: Vec<(Site, super::fresh::Fields)>,
}

fn returns_receiver(program: &ResidualProgram, body: &Solved) -> bool {
    let f = program.function(body.source as usize);
    f.kind.constructible() && !f.kind.is_class_constructor() && tails::transparent(program, body) && body.exits.abrupt.is_none() && body.returned.ty == super::Type::UNDEFINED
}

impl Initializer {
    #[cold]
    pub(super) fn prove(stage: &Abstract, program: &ResidualProgram, body: &Solved, quiet: &super::quiet::Quiet<'_>) -> Option<Self> {
        let f = program.function(body.source as usize);
        if !returns_receiver(program, body)
        {
            return None;
        }
        let mut result: Option<Self> = None;
        let mut children = Vec::new();
        for (pc, (ins, row)) in f.instructions().zip(&body.before).enumerate() {
            let Some(row) = row else { continue };
            if quiet.admits(pc, ins, row) { continue }
            if ins.returns_from_frame() { return None }
            match (ins.op(), row.effect) {
                (Op::LoadConst | Op::Move, None) => {}
                (Op::MakeObjectLiteral, None) => {
                    let site = super::quiet::literal(stage, body, pc, ins)?;
                    children.push((site, super::fresh::Fields::literal(stage.literal_keys(site)?, ins, row)?));
                }
                (Op::SetThisFieldStrict, _) => Self::store(stage, &mut result, row)?,
                (Op::Return, None) => {
                    result.as_mut()?.children = children;
                    return result;
                }
                _ => return None,
            }
        }
        None
    }

    #[cold]
    fn store(stage: &Abstract, result: &mut Option<Self>, row: &Snapshot) -> Option<()> {
        let Effect::Field { base, atom, access: Access::Store(reg) } = row.effect? else { return None };
        let site = views::single(stage, base)?;
        if result.is_none() { *result = Some(Self::fresh(stage, site)?); }
        let record = result.as_mut()?;
        if record.site != site || !stage.data_field(site, atom) { return None }
        record.fields.define(atom, row.slots[reg.index()]);
        Some(())
    }

    #[cold]
    fn fresh(stage: &Abstract, site: Site) -> Option<Self> {
        let Position::Construction(..) = stage.sites[site as usize].0 else { return None };
        let link = *stage.objects.links.get(&site)?;
        let parent = views::single(stage, link)?;
        if !stage.private_prototype(link, parent) || stage.objects.released.contains(site as usize)
        {
            return None;
        }
        Some(Self { site, parent, fields: super::fresh::Fields::default(), children: Vec::new() })
    }

    #[cold]
    pub(super) fn field(&self, site: Site, atom: Atom) -> Option<Slot> {
        if self.site != site { return None }
        self.fields.get(atom)
    }

    #[cold]
    pub(super) fn child(&self, site: Site, atom: Atom) -> Option<Slot> {
        self.children.iter().find(|(id, _)| *id == site)?.1.get(atom)
    }

    pub(super) fn owns(&self, stage: &Abstract, source: u32, pc: usize) -> bool {
        matches!(stage.sites[self.site as usize].0, Position::Construction(owner, at)
            if (owner, at as usize) == (source, pc))
    }

    #[cold]
    pub(super) fn read(
        &self, stage: &Abstract, source: u32, pc: usize, result: Register, read: &Snapshot,
    ) -> Option<(Slot, Site, Atom)> {
        let Effect::Field { base, atom, access: Access::Read(..) } = read.effect? else { return None };
        if !self.owns(stage, source, pc) || views::single(stage, base)? != self.site
            || views::single(stage, read.slots[result.index()])? != self.site
        {
            return None;
        }
        Some((self.field(self.site, atom)?, self.parent, atom))
    }
}

/// A store to an implicit prototype can disappear only when the prototype
/// itself remains private and no direct, inherited or whole-object read remains.
#[cold]
pub(super) fn unread_defaults(stage: &mut Abstract, program: &ResidualProgram, solution: &mut Solution) {
    for body in solution.solved.iter_mut().flatten() {
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        for (pc, ins) in source.code.iter().enumerate() {
            if ins.op() != Op::SetFieldStrict || ins.returns_from_frame() { continue }
            let Some(row) = &body.before[pc] else { continue };
            if !unobserved(stage, &solution.readers, row) { continue }
            if let Some((load, reg)) = private_load(stage, program, source, body, pc, *ins) {
                body.before[load].as_mut().unwrap().effect = Some(Effect::Virtual);
                for row in body.before[load + 1..=pc].iter_mut().flatten() {
                    row.slots[reg.index()] = super::Slot::UNSET;
                }
                body.before[pc].as_mut().unwrap().effect = Some(Effect::Virtual);
            }
        }
    }
}

#[cold]
fn unobserved(stage: &mut Abstract, readers: &super::Readers, row: &Snapshot) -> bool {
    let Some(Effect::Field { base, atom, access: Access::Store(_) }) = row.effect else { return false };
    let Some(site) = views::single(stage, base) else { return false };
    stage.private_default(base, site, atom)
        && readers.observers(site, atom).next().is_none()
}

fn private_load(
    stage: &Abstract, program: &ResidualProgram, source: &Body<'_>, body: &Solved, pc: usize, store: WideInstruction,
) -> Option<(usize, Register)> {
    let reg = store.field_store_register()?;
    if !source.dead_at(program, body.source, pc + 1, reg) || store.register_a() == reg { return None }
    let mut at = pc;
    while !body.leaders.contains(at) {
        at = at.checked_sub(1)?;
        let ins = source.code[at];
        if ins.returns_from_frame() { return None }
        if ins.defined_register()? == reg {
            let row = body.before[at].as_ref()?;
            let Effect::Field { base, atom, access: Access::Read(..) } = row.effect? else { return None };
            super::closure(stage, base)?;
            return (ins.op() == Op::GetField && atom == stage.objects.prototype).then_some((at, reg));
        }
        if !matches!(ins.op(), Op::LoadConst | Op::MakeClosure) { return None }
    }
    None
}
