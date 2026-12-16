//! A private builder's initial fields belong to this invocation. Later
//! writes to other instances at its allocation site widen only the heap.
use super::{Abstract, Atom, Calls, Effect, ProgramSet, Solved, Type, observers, quiet, views};
use crate::bytecode::{FieldLookup, Op, WideInstruction};
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_objects::Position;
use crate::staged::abstract_stage::Site;

#[derive(PartialEq)]
pub(super) enum Fresh {
    Literal(Site, Vec<Atom>),
    Constructed(super::receivers::Initializer),
}

impl Calls {
    #[cold]
    pub(super) fn initial(&mut self, stage: &mut Abstract, set: &ProgramSet<'_>, id: usize, body: &Solved) {
        let next = Fresh::prove(stage, set, body);
        if self.fresh[id] != next {
            self.fresh[id] = next;
            stage.changed(super::readers::Location::InitialFields(id as u32));
            self.wake_callers(id);
        }
    }

    pub(in crate::staged) fn missing(
        &self, stage: &mut Abstract, source: u32, pc: usize, pair: [WideInstruction; 2], rows: &[Option<Snapshot>],
    ) -> Option<crate::bytecode::Register> {
        let [call, read] = pair;
        let [Some(producer), Some(row)] = rows else { return None };
        let Effect::Direct(id) = producer.effect? else { return None };
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
        let result = receiver(call, read)?;
        let absent = match self.fresh[id as usize].as_ref()? {
            Fresh::Constructed(init) if call.op() == Op::Construct =>
                init.read(stage, source, pc, result, row)?.0.ty == Type::UNDEFINED,
            Fresh::Literal(site, keys) if call.op() == Op::Call =>
                views::single(stage, base)? == *site && keys.contains(&atom)
                    && stage.initially_absent(base, *site, atom),
            _ => false,
        };
        absent.then_some(dst)
    }
}

impl Fresh {
    #[cold]
    fn prove(stage: &Abstract, set: &ProgramSet<'_>, body: &Solved) -> Option<Self> {
        if !stage.closed() || stage.escaped() || set.programs().count() != 1 { return None }
        let (program, _) = set.function(body.source);
        let context = set.context(body.source);
        let quiet = quiet::Quiet::new(stage, program, context, &[]);
        let result = observers::PrivateResult::prove(stage, program, context, body, &quiet)?;
        match result {
            observers::PrivateResult::Constructed(init) => Some(Self::Constructed(init)),
            observers::PrivateResult::Literal(site) => {
                let Position::Allocation(owner, at) = stage.sites[site as usize].0 else { return None };
                if owner != body.source { return None }
                let row = body.before[at as usize].as_ref()?;
                let ins = program.function(owner as usize).instruction_at(at as usize);
                let keys = stage.private_literal(site)?;
                let start = ins.register_b().index();
                let values = row.slots.iter().skip(start).take(keys.len());
                let mut missing = Vec::new();
                for (&key, value) in keys.iter().zip(values) {
                    if value.ty == Type::UNDEFINED && keys.iter().filter(|&&k| k == key).nth(1).is_none() {
                        missing.push(key);
                    }
                }
                (!missing.is_empty()).then_some(Self::Literal(site, missing))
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
