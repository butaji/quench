//! The field and object accesses of a function's rows: named reads and stores of records, the static folds that
//! emit nothing, and a construction's record from the arena.
use super::super::homes::{self, Registers};
use super::super::module::Edge;
use super::{Definer, solved};
use quench_layers::engine::closed::{FieldAt, Homes, Rep, StoreAt};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{Register, WideInstruction, for_each_instruction_successor};
use quench_runtime::staged::abstract_frame::AbstractFrame;

impl Definer<'_, '_, '_> {
    /// The places a named read or store of the program's records takes (`objects::Layouts`): `Some(Err(true))` where
    /// the access folds (a read of a value the build holds whole, a store of one), `None` where the instruction is
    /// no such access.
    #[allow(clippy::type_complexity)]
    pub(super) fn field_plans(
        &self,
        pc: usize,
        instruction: WideInstruction,
        before: &AbstractFrame,
    ) -> Result<Option<Result<(Option<FieldAt>, Option<StoreAt>), bool>>, String> {
        use super::super::objects::{Access, access, base_slot};
        let Some(access) = access(instruction, self.module.context) else {
            return Ok(None);
        };
        let (base, atom) = match access {
            Access::Read { base, atom, .. } | Access::Store { base, atom, .. } => (base, atom),
        };
        let base = base_slot(before, base);
        if homes::host(&*self.module.stage(), base).is_some() {
            return Ok(None);
        }
        match access {
            Access::Read { destination, .. } if self.defines_static(pc, instruction, destination)? => {
                return Ok(Some(Err(true)));
            }
            Access::Store { value, .. }
                if homes::rep_of(&*self.module.stage(), before.slots[usize::from(value)])? == Some(Rep::Static)
                    && self.module.layouts.place(&*self.module.stage().sites(base.value), atom).ok().flatten().is_none() =>
            {
                return Ok(Some(Ok((None, Some(StoreAt::Folded)))));
            }
            _ => {}
        }
        let name = || self.module.program.atoms.get(atom as usize).unwrap_or("?").to_owned();
        // A read or store through `null` or `undefined` raises a TypeError, which no sealed place realizes: the
        // solve must prove the base a record.
        let records = quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Object)
            .join(quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Function));
        if !base.ty.is_subtype(records) {
            return Err(format!("a field access of a value that may be no record (`{}`)", name()));
        }
        let place = self
            .module
            .layouts
            .place(&*self.module.stage().sites(base.value), atom)
            .map_err(|why| format!("{why} (`{}`)", name()))?
            .ok_or_else(|| format!("a field that keeps no word read as one (`{}`)", name()))?;
        Ok(Some(Ok(match access {
            Access::Read { .. } => (Some(FieldAt::Sealed(place)), None),
            Access::Store { .. } => (None, Some(StoreAt::Sealed(place))),
        })))
    }

    /// Writes `value` of representation `rep` to `register`'s home.
    pub(super) fn write(
        &mut self,
        register: Register,
        value: ir::Value,
        rep: Rep,
        before: &AbstractFrame,
    ) -> Result<(), String> {
        let mut homes = Registers {
            program: self.module.program,
            vars: &self.vars,
            reps: &self.signature.reps,
            before,
            refused: None,
            this: self.this,
            wrapped: None,
        };
        homes.write(self.builder, register, value, rep);
        homes.refused.map_or(Ok(()), Err)
    }

    /// Whether `instruction` is a Static fold: it only moves a value the build holds whole (a closure of the program,
    /// a constant) into a register or an environment slot, so it emits nothing. Every read of such a slot reads the
    /// value whole too (its fact is the join of its stores), so no store needs to happen.
    pub(super) fn static_fold(
        &self,
        pc: usize,
        instruction: WideInstruction,
        before: &AbstractFrame,
    ) -> Result<bool, String> {
        use quench_runtime::bytecode::Decoder;
        Ok(match instruction.op().staged() {
            Some(
                Decoder::Call
                | Decoder::Property
                | Decoder::Element
                | Decoder::Generic
                | Decoder::Flow,
            )
            | None => false,
            Some(Decoder::Names | Decoder::Local) if instruction.defined_register().is_none() => {
                let stored = before.slots[usize::from(instruction.register_a())];
                homes::rep_of(&*self.module.stage(), stored)? == Some(Rep::Static)
            }
            Some(_) => match instruction.defined_register() {
                Some(register) => self.defines_static(pc, instruction, register)?,
                None => false,
            },
        })
    }

    /// Whether `instruction` at `pc` defines `register` with a value the build holds whole, as the solve holds it
    /// where each successor starts.
    pub(super) fn defines_static(&self, pc: usize, instruction: WideInstruction, register: Register) -> Result<bool, String> {
        let solved = solved(self.module, self.index)?;
        let mut defined = None;
        for_each_instruction_successor(pc, instruction, |successor| {
            if let Some(Some(after)) = solved.before.get(successor) {
                defined = Some(after.slots[usize::from(register)]);
            }
        });
        Ok(match defined {
            Some(slot) => homes::rep_of(&*self.module.stage(), slot)? == Some(Rep::Static),
            None => false,
        })
    }

    /// A record of the construction at `pc`, from the arena: as many words as its site's records keep fields
    /// (`objects::Layouts`), its site the one the solve gives the result the construction defines.
    pub(super) fn allocate(&mut self, pc: usize, result: Register) -> Result<ir::Value, String> {
        let after = self.module.solved[self.index as usize]
            .as_ref()
            .and_then(|solve| solve.before.get(pc + 1).cloned().flatten())
            .ok_or("a construction whose result no instruction reads")?;
        let sites = self.module.stage().sites(after.slots[usize::from(result)].value).to_vec();
        let bytes = sites.iter().map(|&site| self.module.layouts.bytes(site)).max().ok_or("a construction of no site")?;
        let bytes = code::constant(self.builder, types::I64, bytes as i64);
        Ok(self.edge(Edge::Allocate, &[bytes])[0])
    }
}
