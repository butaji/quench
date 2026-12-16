//! A load of a just-written private field can reuse the writer's register.
//! The abstract cell supplies identity, never the value of an instance.
use super::{Abstract, Body, DecodeContext, Slot, Solution, Solved, views};
use crate::ResidualProgram;
use crate::bytecode::{Atom, Register};
use crate::staged::Operation;
use crate::staged::abstract_frame::{Access, Effect};
use crate::staged::abstract_stage::Site;
use crate::staged::proofs::{ClosedRep, rep_of_slot};

struct Write {
    site: Site,
    atom: Atom,
    receiver: Register,
    source: Register,
    value: Slot,
    rep: ClosedRep,
}

type Op = Operation<(), ()>;

enum Consumer {
    Read(usize),
    ReusedKey { load: usize, read: usize },
}

impl Write {
    fn at(stage: &Abstract, body: &Solved, pc: usize, op: Op) -> Option<Self> {
        let row = body.before[pc].as_ref()?;
        let Effect::Field { base, atom, access: Access::Store(source) } = row.effect? else {
            return None;
        };
        let receiver = match op {
            Op::SetField { base: Some(r), .. } | Op::ElementWrite { base: r, .. } => r,
            _ => return None,
        };
        let site = views::single(stage, base)?;
        let value = row.slots[source.index()];
        let rep = rep_of_slot(stage, value).ok()??;
        if !stage.typed_table(site) || stage.objects.links.contains_key(&site) {
            // An own numeric field shadows an index redirect. Do not
            // generalize that fact to missing keys or computed stores.
            if !matches!(op, Op::SetField { .. })
                || !super::scalarize::private_fields(stage, site)?.contains(&atom)
                || !stage.objects.definite.contains(&(site, atom))
            {
                return None;
            }
            if stage.typed_table(site) {
                super::reaching::Store::private_field(stage, site, atom)?;
            }
        }
        if stage.objects.released.contains(site as usize)
            || !stage.data_field(site, atom)
            || !matches!(rep, ClosedRep::Byte | ClosedRep::Int32 | ClosedRep::Float64)
        {
            return None;
        }
        Some(Self { site, atom, receiver, source, value, rep })
    }

    fn matches(&self, stage: &Abstract, body: &Solved, source: &Body<'_>, pc: usize, op: Op) -> Option<()> {
        let row = body.before.get(pc)?.as_ref()?;
        let Effect::Field { base, atom, access: Access::Read(destination, _) } = row.effect? else {
            return None;
        };
        let receiver = match op {
            Op::GetField { base, .. } => base.register_index()?,
            Op::ElementRead { base, .. } => base,
            _ => return None,
        };
        let result = body.normal_result(pc, source.code[pc], destination)?;
        (self.receiver == receiver
            && self.atom == atom
            && self.site == views::single(stage, base)?
            && rep_of_slot(stage, result).ok()?? == self.rep)
            .then_some(())
    }

    /// A key constant can reuse the writer's register. Its definition
    /// may disappear only if the forwarded read was its last use.
    fn consumer(
        &self,
        stage: &Abstract,
        program: &ResidualProgram,
        context: DecodeContext<'_>,
        body: &Solved,
        source: &Body<'_>,
        pc: usize,
    ) -> Option<(Consumer, Op)> {
        let next = pc + 1;
        let ins = *source.code.get(next)?;
        if body.leaders.contains(next) || ins.returns_from_frame() {
            return None;
        }
        // A field path must preserve both the receiver identity and
        // the physical register containing this particular stored value.
        if let Some((read, atom, _)) = super::reaching::Store::first_field(
            stage, source, body, pc, self.receiver, self.site,
        ) {
            if atom != self.atom || source.code[next..read].iter().any(|ins|
                ins.returns_from_frame() || ins.written_registers().any(|r| r == self.source)
            ) {
                return None;
            }
            return Some((Consumer::Read(read), Op::decode(source.code[read], context)?));
        }
        let op = Op::decode(ins, context)?;
        let Op::LoadConst { destination, .. } = op else { return Some((Consumer::Read(next), op)) };
        let read = next + 1;
        if destination != self.source
            || destination == self.receiver
            || body.leaders.contains(read)
            || read + 1 >= source.code.len()
            || !source.dead_at(program, body.source, read + 1, destination)
        {
            return None;
        }
        let op = Op::decode(source.code[read], context)?;
        let Op::ElementRead { key, .. } = op else { return None };
        (key.register_index()? == destination).then_some((Consumer::ReusedKey { load: next, read }, op))
    }
}

pub(super) fn fields(
    stage: &Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    solution: &mut Solution,
) {
    for (index, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        for (pc, &ins) in source.code.iter().enumerate() {
            if !matches!(
                body.before[pc].as_ref().and_then(|r| r.effect),
                Some(Effect::Field { access: Access::Store(_), .. })
            ) || ins.returns_from_frame()
            {
                continue;
            }
            let Some(write) = Op::decode(ins, context).and_then(|op| Write::at(stage, body, pc, op)) else {
                continue;
            };
            let Some((consumer, op)) = write.consumer(stage, program, context, body, source, pc) else {
                continue;
            };
            let read = match consumer {
                Consumer::Read(read) | Consumer::ReusedKey { read, .. } => read,
            };
            if source.code[read].returns_from_frame()
                || write.matches(stage, body, source, read, op).is_none()
            {
                continue;
            }
            if let Consumer::ReusedKey { load, .. } = consumer {
                body.before[load].as_mut().unwrap().effect = Some(Effect::Virtual);
            }
            let row = body.before[read].as_mut().unwrap();
            row.slots[write.source.index()] = write.value;
            row.effect = Some(Effect::Alias(write.source));
            solution.readers.retire_read(write.site, write.atom, (index, read));
            if solution.readers.observers(write.site, write.atom).next().is_none() {
                body.before[pc].as_mut().unwrap().effect = Some(Effect::Virtual);
            }
        }
    }
}
