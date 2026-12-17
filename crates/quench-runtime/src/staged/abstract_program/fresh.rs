//! A private builder's initial fields belong to this invocation. Later
//! writes to other instances at its allocation site widen only the heap.
use super::{Abstract, Atom, Calls, Effect, ProgramSet, ResidualProgram, Solved, Slot, Type, observers, quiet, views};
use crate::bytecode::{FieldLookup, Op, WideInstruction};
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_stage::Site;

#[derive(PartialEq)]
pub(super) enum Fresh {
    Literal(Site, Fields),
    Constructed(super::receivers::Initializer),
}

/// Both construction forms preserve definition order. An unknown later
/// definition hides an earlier constant just as a known one does.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Fields(Vec<(Atom, Slot)>);

impl Fields {
    pub(super) fn literal(stage: &Abstract, site: Site, row: &Snapshot) -> Option<Self> {
        let mut fields = Self::default();
        for (key, register) in stage.literal_inputs(site)? {
            if fields.get(key).is_some() { return None }
            fields.define(key, row.slots[register.index()]);
        }
        Some(fields)
    }

    pub(super) fn define(&mut self, key: Atom, value: Slot) {
        self.0.push((key, value));
    }

    pub(super) fn single(&self) -> Option<(Atom, Slot)> {
        let &[field] = self.0.as_slice() else { return None };
        Some(field)
    }

    #[cold]
    pub(super) fn get(&self, key: Atom) -> Option<Slot> {
        self.0.iter().rev().find(|(k, _)| *k == key).map(|(_, value)| *value)
    }
}

impl Calls {
    #[cold]
    pub(super) fn initial(&mut self, stage: &mut Abstract, set: &ProgramSet<'_>, id: usize, body: &Solved) {
        self.summarize_quiet(stage, set, id, body);
        self.summarize_update(stage, set, id, body);
        let next = Fresh::prove(stage, set, body);
        if self.fresh[id] != next {
            self.fresh[id] = next;
            stage.changed(super::readers::Location::InitialFields(id as u32));
            self.wake_callers(id);
        }
    }

    pub(in crate::staged) fn initial_read(
        &self, stage: &mut Abstract, source: u32, pc: usize, pair: [WideInstruction; 2], rows: [&Option<Snapshot>; 2],
    ) -> Option<(crate::bytecode::Register, Slot)> {
        let read = Initial::prove(stage, &self.fresh, source, pc, pair, rows)?;
        Some((read.dst, read.value(stage)?))
    }
}

pub(super) struct Initial {
    pub(super) site: Site,
    pub(super) atom: Atom,
    pub(super) dst: crate::bytecode::Register,
    pub(super) base: Slot,
    pub(super) slot: Slot,
}

impl Initial {
    pub(super) fn prove(
        stage: &Abstract, facts: &[Option<Fresh>], source: u32, pc: usize,
        [call, read]: [WideInstruction; 2], rows: [&Option<Snapshot>; 2],
    ) -> Option<Self> {
        let [Some(producer), Some(row)] = rows else { return None };
        let Effect::Direct(id) = producer.effect? else { return None };
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
        let result = receiver(call, read)?;
        let fresh = facts.get(id as usize)?.as_ref()?;
        let site = views::single(stage, base)?;
        if !fresh.owns(stage, source, pc, call.op(), producer) { return None }
        if views::single(stage, row.slots[result.index()])? != site { return None }
        let slot = fresh.field(stage, site, atom)?;
        Some(Self { site, atom, dst, base, slot })
    }

    pub(super) fn value(&self, stage: &mut Abstract) -> Option<Slot> {
        if self.slot.ty == Type::language(crate::ValueType::Null) { return Some(self.slot) }
        if self.slot.ty == Type::UNDEFINED {
            if stage.typed_table(self.site) && !stage.initially_absent(self.base, self.site, self.atom) { return None }
            return Some(super::super::abstract_objects::undefined());
        }
        exact_int(self.slot)?;
        Some(self.slot)
    }
}

impl Fresh {
    /// A packed invocation has the same normal result as a register call
    /// once the flow solver has recovered its argument window. This says
    /// nothing about whether evaluating the arguments can be skipped.
    pub(super) fn literal_call(op: Op, row: &Snapshot) -> bool {
        op == Op::Call || (op == Op::CallArray && matches!(row.arguments, Some(crate::staged::Arguments::Window { .. })))
    }

    fn owns(&self, stage: &Abstract, source: u32, pc: usize, op: Op, row: &Snapshot) -> bool {
        match self {
            Self::Constructed(init) => op == Op::Construct && init.owns(stage, source, pc),
            Self::Literal(..) => Self::literal_call(op, row),
        }
    }

    pub(super) fn field(&self, stage: &Abstract, site: Site, atom: Atom) -> Option<Slot> {
        match self {
            Self::Constructed(init) => init.field(site, atom),
            Self::Literal(id, fields) if *id == site => {
                stage.private_fields(site)?;
                fields.get(atom)
            }
            _ => None,
        }
    }

    /// The allocation must supply the sole reachable return, whether
    /// fused or explicit. Effects before the allocation still execute.
    fn returned_literal(stage: &Abstract, program: &ResidualProgram, body: &Solved,
        context: super::DecodeContext<'_>, quiet: &quiet::Quiet<'_>) -> Option<Self> {
        if !super::tails::transparent(program, body) { return None }
        let site = views::single(stage, body.returned)?;
        let at = body.allocation_pc(stage, site)? as usize;
        let function = program.function(body.source as usize);
        let make = function.instruction_at(at);
        if !matches!(make.op(), Op::MakeObjectLiteral | Op::MakeObject2) { return None }
        let row = body.before[at].as_ref()?;
        let exit = if make.returns_from_frame() {
            at
        } else if stage.objects.links.contains_key(&site) {
            // A resolved descriptor install returns its target. Follow
            // actual copies from this allocation, never just the site.
            if body.exits.abrupt.is_some() || row.effect.is_some() { return None }
            let (end, _) = observers::PrivateResult::literal_exit(stage, program, context, body, quiet, at)?;
            if (at+1..=end).any(|pc| body.leaders.contains(pc)) { return None }
            end
        } else {
            let next = at + 1;
            let after = body.before.get(next)?.as_ref()?;
            let ret = function.instruction_at(next);
            if body.leaders.contains(next) || body.exits.abrupt.is_some()
                || row.effect.is_some() || after.effect.is_some()
                || ret.op() != Op::Return || make.defined_register()? != ret.register_a()
                || views::single(stage, after.slots[ret.register_a().index()])? != site { return None }
            next
        };
        if function.instructions().enumerate().any(|(pc, ins)| {
            pc != exit && body.before[pc].is_some() && (ins.returns_from_frame() || ins.op() == Op::Return)
        }) { return None }
        Some(Self::Literal(site, Fields::literal(stage, site, row)?))
    }

    #[cold]
    fn prove(stage: &Abstract, set: &ProgramSet<'_>, body: &Solved) -> Option<Self> {
        if !stage.closed() || stage.escaped() || set.programs().count() != 1 { return None }
        let (program, _) = set.function(body.source);
        let context = set.context(body.source);
        let quiet = quiet::Quiet::new(stage, program, context, &[]);
        if let Some(literal) = Self::returned_literal(stage, program, body, context, &quiet) { return Some(literal) }
        let result = observers::PrivateResult::prove(stage, program, context, body, &quiet)?;
        match result {
            observers::PrivateResult::Constructed(init) => Some(Self::Constructed(init)),
            observers::PrivateResult::Literal(site) => {
                let at = body.allocation_pc(stage, site)?;
                let row = body.before[at as usize].as_ref()?;
                Some(Self::Literal(site, Fields::literal(stage, site, row)?))
            }
            _ => None,
        }
    }
}

pub(super) fn receiver(call: WideInstruction, read: WideInstruction) -> Option<crate::bytecode::Register> {
    let FieldLookup::Atom { base, .. } = read.field_lookup()? else { return None };
    let result = call.defined_register()?;
    (base.register_index()? == result).then_some(result)
}

pub(super) fn exact_int(value: Slot) -> Option<crate::Value> {
    let number = super::super::abstract_host::numbers::exact_number(value)?;
    number.as_int().map(|_| number)
}
