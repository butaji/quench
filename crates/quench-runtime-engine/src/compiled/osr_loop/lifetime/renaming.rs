//! The analysis renaming of a loop: each register's webs and identities, and the loop's
//! instructions naming them (`admit_lifetime_roles`).

use super::*;

impl Renaming {
    /// The renaming of `flow`'s webs, and its canonical instructions: the webs' identities, or the
    /// reason it declines (an array read with no entry root, too many identities).
    pub(super) fn of(
        flow: LoopRegion,
        values: Webs,
        pinned: BTreeSet<Register>,
    ) -> Result<(Self, Vec<WideInstruction>), &'static str> {
        let canonical =
            canonical_arrays(&flow, &values).ok_or("an array read has no single entry root")?;
        let roots = analysis_roots(&values, &flow);
        let (identities, original) =
            identities(&values, &flow, &roots, &pinned).ok_or("too many value identities")?;
        Ok((
            Self {
                flow,
                values,
                pinned,
                identities,
                original,
            },
            canonical,
        ))
    }

    /// The loop's `canonical` instructions naming analysis registers; `None` (declined) where an
    /// operand does not rename.
    pub(super) fn instructions(
        &self,
        header: u32,
        canonical: &[WideInstruction],
    ) -> Option<Vec<WideInstruction>> {
        canonical
            .iter()
            .copied()
            .enumerate()
            .map(|(offset, instruction)| {
                self.instruction(header + offset as u32, instruction)
                    .or_else(|| {
                        declined(
                            header,
                            &format!(
                                "an operand of {:?} at offset {offset} does not rename",
                                instruction.op()
                            ),
                        )
                        .and(None)
                    })
            })
            .collect()
    }

    /// `instruction` at `pc` naming analysis registers; `None` where an operand does not rename.
    fn instruction(&self, pc: u32, instruction: WideInstruction) -> Option<WideInstruction> {
        let a = self.field(pc, instruction, InstructionField::A, instruction.a())?;
        let b = self.field(pc, instruction, InstructionField::B, instruction.b())?;
        let c = self.field(pc, instruction, InstructionField::C, instruction.c())?;
        Some(WideInstruction::new(
            instruction.op(),
            a,
            b,
            c,
            instruction.imm(),
        ))
    }

    fn read(&self, pc: u32, register: Register) -> Option<Register> {
        self.identities
            .get(&self.values.read(&self.flow, pc, register))
            .copied()
    }

    /// The field `field` of `instruction`, whose raw value is `raw`, naming analysis registers.
    fn field(
        &self,
        pc: u32,
        instruction: WideInstruction,
        field: InstructionField,
        raw: u16,
    ) -> Option<u16> {
        Some(match instruction.op().field_layout(field) {
            FieldLayout::ResultRegister => self.result(pc, instruction, raw)?,
            FieldLayout::Register => self.read(pc, raw)?,
            FieldLayout::Operand | FieldLayout::NumericIndexOperand => {
                let operand = Operand(raw);
                match operand.kind()? {
                    OperandKind::Register => Operand::register(self.read(pc, operand.payload())?).0,
                    OperandKind::Constant => raw,
                    _ => return None,
                }
            }
            // `this` and a nested lookup's site name no register here.
            FieldLayout::FieldBase => match FieldBase(raw).register_index() {
                Some(register) => FieldBase::register(self.read(pc, register)?).0,
                None => raw,
            },
            _ => raw,
        })
    }

    /// The analysis register of `instruction`'s result: its web's, or for a result no web tracks
    /// (a call's) its pinned register.
    fn result(&self, pc: u32, instruction: WideInstruction, raw: u16) -> Option<u16> {
        if instruction.result_flags() != 0 {
            return None;
        }
        if number_definition(instruction).is_none() {
            return self.pinned.contains(&raw).then_some(raw);
        }
        self.identities
            .get(&self.values.defined(&self.flow, pc))
            .copied()
    }
}
