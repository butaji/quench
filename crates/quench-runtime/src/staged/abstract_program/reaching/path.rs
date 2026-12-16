//! A local identity is a particular execution of the allocation row.
//! Site equality alone cannot prove that two temporaries hold that identity.
use super::{Abstract, Access, Atom, Body, Effect, Op, Position, Register, ResidualProgram, Snapshot, Solved, Store, WideInstruction, views};
use crate::bytecode::FieldLookup;
use smallvec::SmallVec;

#[derive(Clone, Copy, PartialEq)]
enum Alias {
    Value,
    Wrapped(Atom),
}

#[derive(Default)]
pub(in crate::staged) struct Path {
    aliases: SmallVec<[(Register, Alias); 4]>,
    edits: SmallVec<[usize; 4]>,
}

impl Path {
    #[cold]
    fn get(&self, register: Register) -> Option<Alias> {
        self.aliases.iter().find(|(r, _)| *r == register).map(|(_, kind)| *kind)
    }

    fn forget(&mut self, register: Register) {
        self.aliases.retain(|(r, _)| *r != register);
    }

    fn define(&mut self, pc: usize, dst: Register, kind: Alias) {
        self.forget(dst);
        self.aliases.push((dst, kind));
        self.edits.push(pc);
    }

    fn projection(&self, ins: WideInstruction, row: &Snapshot) -> Option<Alias> {
        match (ins.op(), row.effect) {
            (Op::Move, None) => self.get(ins.register_b()),
            (Op::GetField, Some(Effect::Field { atom, access: Access::Read(..), .. })) => {
                let FieldLookup::Atom { base, .. } = ins.field_lookup()? else { return None };
                (self.get(base.register_index()?)? == Alias::Wrapped(atom)).then_some(Alias::Value)
            }
            _ => None,
        }
    }

    fn wrapper(&self, stage: &Abstract, ins: WideInstruction, after: &Snapshot) -> Option<Alias> {
        if self.get(ins.register_b())? != Alias::Value { return None }
        let site = views::single(stage, after.slots[ins.defined_register()?.index()])?;
        stage.plain_indexed_literal(site)?;
        let &[atom] = stage.literal_keys(site)? else { return None };
        Some(Alias::Wrapped(atom))
    }

    #[cold]
    pub(in crate::staged) fn prove(
        store: &Store, stage: &Abstract, owner: u32, block: std::ops::Range<usize>, code: &[WideInstruction], rows: &[Option<Snapshot>],
    ) -> Option<Self> {
        let Position::Allocation(source, at) = stage.sites[store.site as usize].0 else { return None };
        let start = at as usize;
        let read = block.end;
        if source != owner || start < block.start || start >= store.pc || code[start].op() != Op::MakeObjectLiteral { return None }
        let mut path = Self::default();
        path.define(start, code[start].defined_register()?, Alias::Value);
        for pc in start + 1..read {
            if pc == store.pc {
                if path.get(store.receiver)? != Alias::Value { return None }
            } else {
                path.step(store, stage, pc, code[pc], rows)?;
            }
        }
        let base = code[read].operand_b().register_index()?;
        if path.get(base)? != Alias::Value { return None }
        path.forget(code[read].defined_register()?);
        Some(path)
    }

    fn step(&mut self, store: &Store, stage: &Abstract, pc: usize, ins: WideInstruction, rows: &[Option<Snapshot>]) -> Option<()> {
        let row = rows[pc].as_ref()?;
        if ins.returns_from_frame() { return None }
        if ins.op() == Op::MakeObjectLiteral {
            let wrapper = self.wrapper(stage, ins, rows[pc + 1].as_ref()?)?;
            self.define(pc, ins.defined_register()?, wrapper);
        } else if let Some(kind) = self.projection(ins, row) {
            self.define(pc, ins.defined_register()?, kind);
        } else {
            if ins.op() == Op::Move || !store.preserved(stage, ins, row) { return None }
            for reg in ins.written_registers() { self.forget(reg); }
        }
        Some(())
    }

    #[cold]
    pub(in crate::staged) fn retire(self, program: &ResidualProgram, source: &Body<'_>, body: &Solved, read: usize)
        -> Option<SmallVec<[usize; 4]>> {
        if self.aliases.iter().any(|&(reg, _)| !source.dead_at(program, body.source, read + 1, reg)) { return None }
        Some(self.edits)
    }
}
