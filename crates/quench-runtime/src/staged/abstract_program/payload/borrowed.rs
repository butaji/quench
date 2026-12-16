//! A receiver confined to one activation may travel through a parameter cell.
//! Keep the cell and its proved extent. Change its payload only when every
//! consumer, including the applied window of a packed call, agrees.
use super::{
    Abstract, Access, Edit, Effect, Operation, Payload, ProgramSet, RegisterSet, Solved, single,
    transfer,
};
use crate::bytecode::{Register, WideInstruction};
use crate::staged::abstract_bindings::ParameterHome;
use crate::staged::abstract_frame::Snapshot;
use crate::staged::{CallOperation, Callee, Invocation, Receiver};
use crate::typed_ir::Type;

type Row = Operation<(), ()>;

struct Borrowed {
    payload: Payload,
    store: usize,
}

struct Proof<'a, 'p> {
    stage: &'a Abstract,
    set: &'a ProgramSet<'p>,
    solved: &'a [Option<Solved>],
    record: &'a Borrowed,
}

/// The installed writer and every read must name one address. A second
/// writer, even of the same site, would need a new extent proof.
#[derive(Default)]
struct Cell {
    address: Option<u16>,
    written: bool,
}

impl Cell {
    fn access(&mut self, slot: u16, write: bool) -> Option<()> {
        if *self.address.get_or_insert(slot) != slot || write && self.written {
            return None;
        }
        self.written |= write;
        Some(())
    }
}

#[cold]
pub(in crate::staged::abstract_program) fn replace_borrowed(
    stage: &Abstract,
    set: &ProgramSet<'_>,
    solved: &mut [Option<Solved>],
) {
    if !stage.closed() || stage.escaped() {
        return;
    }
    for owner in 0..solved.len() {
        let Some(body) = &solved[owner] else { continue };
        let Some(record) = Borrowed::new(stage, set, owner, body) else {
            continue;
        };
        let proof = Proof {
            stage,
            set,
            solved,
            record: &record,
        };
        if let Some(edits) = proof.edits() {
            record.payload.apply(stage, solved, edits);
        }
    }
}

impl Borrowed {
    fn new(stage: &Abstract, set: &ProgramSet<'_>, owner: usize, body: &Solved) -> Option<Self> {
        let (site, destination) = Payload::fresh(stage, set, body)?;
        if !stage.allocated_per_activation(body.source, 0) {
            return None;
        }
        let first = body.before.first()?.as_ref()?;
        let function = set.record(body.source);
        let store = Self::initializer(set, body, destination)?;
        let row = body.before[store].as_ref()?;
        let Effect::Field {
            base,
            atom,
            access: Access::Store(input),
        } = row.effect?
        else {
            return None;
        };
        if single(stage, base)? != site || single(stage, row.slots[destination.index()])? != site {
            return None;
        }
        let value = *first.slots.get(input.index())?;
        if !value.ty.is_subtype(Type::NUMBER)
            || row.slots[input.index()] != value
            || input == destination
            || input.index() >= usize::from(function.params)
        {
            return None;
        }
        let payload = Payload {
            site,
            atom,
            value,
            input,
            owner,
            constants: Default::default(),
        };
        Some(Self { payload, store })
    }

    /// Copies before initialization receive the same scalar at allocation.
    /// No branch, call or other observation may intervene.
    fn initializer(set: &ProgramSet<'_>, body: &Solved, dst: Register) -> Option<usize> {
        let ctx = set.context(body.source);
        let code = set.record(body.source).instructions().skip(1);
        for (pc, ins) in (1..).zip(code) {
            let row = body.before[pc].as_ref()?;
            if body.leaders.contains(pc) || ins.returns_from_frame() {
                return None;
            }
            match Row::decode(ins, ctx)? {
                Row::Move {
                    source,
                    destination,
                } if source == dst && destination != dst && row.effect.is_none() => {}
                Row::SetField {
                    base: Some(base), ..
                } if base == dst => return Some(pc),
                _ => return None,
            }
        }
        None
    }
}

impl Proof<'_, '_> {
    #[cold]
    fn edits(&self) -> Option<Vec<Edit>> {
        let p = &self.record.payload;
        let mut edits = vec![
            Edit {
                body: p.owner,
                pc: 0,
                effect: Effect::Alias(p.input),
            },
            Edit {
                body: p.owner,
                pc: self.record.store,
                effect: Effect::Virtual,
            },
        ];
        let mut cell = Cell::default();
        for (index, body) in self.solved.iter().enumerate() {
            let Some(body) = body else { continue };
            self.body(index, body, &mut cell, &mut edits)?;
        }
        cell.written.then_some(edits)
    }

    #[cold]
    fn local(&self, body: &Solved) -> bool {
        let p = &self.record.payload;
        let exits = body.exits.normal.into_iter().chain(body.exits.abrupt);
        !p.touches(self.stage, body.returned)
            && !exits.into_iter().any(|v| p.touches(self.stage, v))
    }

    #[cold]
    fn body(
        &self,
        index: usize,
        body: &Solved,
        cell: &mut Cell,
        edits: &mut Vec<Edit>,
    ) -> Option<()> {
        let p = &self.record.payload;
        let function = self.set.record(body.source);
        if u32::from(function.registers) > RegisterSet::BITS || !self.local(body) {
            return None;
        }
        for (pc, ins) in function.instructions().enumerate() {
            let Some(row) = &body.before[pc] else {
                continue;
            };
            if index == p.owner && pc == self.record.store {
                continue;
            }
            if p.touches(self.stage, row.this) {
                return None;
            }
            if let Some(effect) = self.binding(index, row, cell)? {
                edits.push(Edit {
                    body: index,
                    pc,
                    effect,
                });
            }
            if let Some(effect) = self.read(body, row, ins)? {
                edits.push(Edit {
                    body: index,
                    pc,
                    effect,
                });
            }
        }
        Some(())
    }

    fn binding(&self, index: usize, row: &Snapshot, cell: &mut Cell) -> Option<Option<Effect>> {
        let p = &self.record.payload;
        let Some(Effect::Environment { slot, value, write }) = row.effect else {
            return Some(None);
        };
        if !p.observed(self.stage, value)? {
            return Some(None);
        }
        if write && index != p.owner {
            return None;
        }
        cell.access(slot, write)?;
        Some(Some(Effect::Environment {
            slot,
            value: p.value,
            write,
        }))
    }

    fn read(&self, body: &Solved, row: &Snapshot, ins: WideInstruction) -> Option<Option<Effect>> {
        let (program, _) = self.set.function(body.source);
        let op = Row::decode(ins, self.set.context(body.source));
        if let Some(Row::Call(CallOperation::Site(call))) =
            op.map(|op| op.project_with(row.arguments, row.effect))
        {
            self.call(program, row, call)?;
            return Some(None);
        }
        let (reads, _) = transfer(
            ins,
            program,
            &program.field_sites,
            &program.superinstructions,
        );
        self.registers(row, op, reads)
    }

    fn registers(
        &self,
        row: &Snapshot,
        op: Option<Row>,
        reads: RegisterSet,
    ) -> Option<Option<Effect>> {
        let p = &self.record.payload;
        for reg in reads.members() {
            if !p.observed(self.stage, *row.slots.get(reg)?)? {
                continue;
            }
            match (op?, row.effect) {
                (
                    Row::Move { source, .. },
                    None | Some(Effect::Environment { write: true, .. }),
                ) if source.index() == reg => {}
                (
                    Row::GetField { base, .. },
                    Some(Effect::Field {
                        atom,
                        access: Access::Read(..),
                        ..
                    }),
                ) if atom == p.atom && base.register_index()?.index() == reg => {
                    return Some(Some(Effect::Alias(base.register_index()?)));
                }
                (_, Some(Effect::Pack(Some(_)))) => {}
                _ => return None,
            }
        }
        Some(None)
    }

    fn call(
        &self,
        program: &crate::ResidualProgram,
        row: &Snapshot,
        call: Invocation,
    ) -> Option<()> {
        let p = &self.record.payload;
        if let Callee::Register(reg) = call.callee
            && p.observed(self.stage, row.slots[reg.index()])?
        {
            return None;
        }
        if let Receiver::Register(reg) = call.receiver
            && p.observed(self.stage, row.slots[reg.index()])?
        {
            return None;
        }
        for (i, reg) in call
            .arguments
            .registers(&program.method_arguments)
            .enumerate()
        {
            if p.observed(self.stage, *row.slots.get(reg.index())?)? {
                if call.forwards || call.constructs() {
                    return None;
                }
                self.parameter(row.effect?, u16::try_from(i).ok()?)?;
            }
        }
        Some(())
    }

    fn parameter(&self, effect: Effect, position: u16) -> Option<()> {
        let Effect::Direct(id) = effect else {
            return None;
        };
        let target = self.solved.get(id as usize)?.as_ref()?.source;
        let home = self.stage.bindings().homes.get(&(target, position))?;
        let value = self.stage.captured_parameter(target, position)?;
        (matches!(home, ParameterHome::Cell(_))
            && single(self.stage, value)? == self.record.payload.site)
            .then_some(())
    }
}
