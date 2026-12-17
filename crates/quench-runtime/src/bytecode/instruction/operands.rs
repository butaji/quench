use super::*;

impl WideInstruction {
    /// Whether the instruction resolves a name through bindings its function's scope chain
    /// may hold only at run time, which needs the bindings of every enclosing activation in
    /// its environment: a `ResolveName` of a `with` or direct-eval reference, or a direct
    /// or parameter-scope `eval`. A strict assignment's resolution of a name no enclosing
    /// scope binds statically (its `ResolveName` flag set,
    /// `needs_strict_global_reference_capture`) meets only bindings a `with` or `eval`
    /// makes, whose own functions those mark, and otherwise the global object.
    pub fn resolves_dynamic_scope(self) -> bool {
        match self.op() {
            Op::ResolveName => self.boolean_field(InstructionField::B) != Some(true),
            op if op.is_call_with_eval_flags() => {
                ImmediateLayout::direct_eval(self.imm())
                    || ImmediateLayout::parameter_eval(self.imm())
            }
            _ => false,
        }
    }
    /// The frame-local slots this instruction reads or writes: its local-slot immediate, a
    /// fused numeric store target, and local operands. Every frame-local access names its
    /// slot one of these ways.
    pub(crate) fn addressed_local_slots(self) -> impl Iterator<Item = u16> {
        LocalSlots {
            instruction: self,
            remaining: LOCAL_SOURCES[self.op() as usize],
        }
    }
}

/// Project the catalog once. Only the tag, flags and slot values depend on
/// the instruction. Source order is observable by readers taking the first slot.
#[derive(Clone, Copy)]
enum LocalSource {
    Immediate,
    NumericTarget,
    FieldBase,
    Operand(InstructionField),
}

impl LocalSource {
    const ORDER: [Self; 3 + InstructionField::ALL.len()] = [
        Self::Immediate,
        Self::NumericTarget,
        Self::FieldBase,
        Self::Operand(InstructionField::A),
        Self::Operand(InstructionField::B),
        Self::Operand(InstructionField::C),
    ];

    const fn present(self, op: Op) -> bool {
        match self {
            Self::Immediate => matches!(op.immediate_role(), ImmediateRole::LocalSlot),
            Self::NumericTarget => op.result_layout().allows_numeric_local(),
            Self::FieldBase => matches!(op.immediate_role(), ImmediateRole::FieldLookup),
            Self::Operand(field) => op.field_layout(field).holds_operand(),
        }
    }

    fn slot(self, instruction: WideInstruction) -> Option<u16> {
        match self {
            Self::Immediate => u16::try_from(instruction.imm()).ok(),
            Self::NumericTarget => instruction.numeric_local_target(),
            Self::FieldBase => instruction.local_field_base(),
            Self::Operand(field) => Operand(instruction.field_value(field)).local_index(),
        }
    }
}

#[derive(Clone, Copy)]
struct LocalSources(u8);

impl LocalSources {
    const fn project(op: Op) -> Self {
        let mut mask = 0;
        let mut i = 0;
        while i < LocalSource::ORDER.len() {
            if LocalSource::ORDER[i].present(op) {
                mask |= 1 << i;
            }
            i += 1;
        }
        Self(mask)
    }
}

const LOCAL_SOURCES: [LocalSources; Op::COUNT] =
    crate::bytecode::op_table!(LocalSources(0), op => LocalSources::project(op));

struct LocalSlots {
    instruction: WideInstruction,
    remaining: LocalSources,
}

impl Iterator for LocalSlots {
    type Item = u16;

    fn next(&mut self) -> Option<u16> {
        while self.remaining.0 != 0 {
            let index = self.remaining.0.trailing_zeros() as usize;
            self.remaining.0 &= self.remaining.0 - 1;
            if let Some(slot) = LocalSource::ORDER[index].slot(self.instruction) {
                return Some(slot);
            }
        }
        None
    }
}

#[cfg(test)]
#[test]
fn projected_local_slots_match_layout_order() {
    for op in (0..Op::COUNT).filter_map(Op::from_index) {
        for raw in [0, 1, 0x2000, 0x4003, 0x8005, 0xc007, u16::MAX] {
            for imm in [0, 19, u32::from(u16::MAX), u32::MAX] {
                let row = WideInstruction::new(op, raw, raw ^ 1, raw ^ 2, imm);
                let expected = row
                    .immediate_as(ImmediateRole::LocalSlot)
                    .and_then(|n| u16::try_from(n).ok())
                    .into_iter()
                    .chain(row.numeric_local_target())
                    .chain(row.local_field_base())
                    .chain(InstructionField::ALL.iter().filter_map(|&field| {
                        op.field_layout(field)
                            .holds_operand()
                            .then(|| Operand(row.field_value(field)).local_index())
                            .flatten()
                    }));
                assert!(row.addressed_local_slots().eq(expected), "{row:?}");
            }
        }
    }
}
