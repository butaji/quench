//! The register outputs of an opcode, projected from its layout and traits.
use super::*;

#[derive(Clone, Copy)]
enum Write {
    Result,
    Field(InstructionField),
    Optional,
    Numeric,
    First,
    Second,
    Fill,
    Loop(InstructionField),
}

impl Source for Write {
    const ORDER: &'static [Self] = &[
        Self::Result,
        Self::Field(InstructionField::A),
        Self::Optional,
        Self::Numeric,
        Self::Field(InstructionField::B),
        Self::Field(InstructionField::C),
        Self::First,
        Self::Second,
        Self::Fill,
        Self::Loop(InstructionField::A),
        Self::Loop(InstructionField::B),
    ];
}

impl Write {
    // Output encodings fix their field. A window consumes the rest of the
    // iterator, so each row may name at most one.
    const fn validate(op: Op) {
        let mut windows = op.traits().has(Traits::REGISTER_FILL) as usize;
        let mut i = 0;
        while i < InstructionField::ALL.len() {
            let field = InstructionField::ALL[i];
            match op.field_layout(field) {
                FieldLayout::ResultRegister => assert!(matches!(field, InstructionField::A)),
                FieldLayout::NumericLocalTarget | FieldLayout::OptionalRegister => {
                    assert!(matches!(field, InstructionField::B))
                }
                FieldLayout::LoopWindowBase => {
                    assert!(matches!(field, InstructionField::A | InstructionField::B));
                    windows += 1;
                }
                _ => {}
            }
            i += 1;
        }
        assert!(windows <= 1);
    }

    const fn present(self, op: Op) -> bool {
        match self {
            Self::Result => {
                Self::validate(op);
                op.has_result_register()
            }
            Self::Field(field) => op.field_layout(field).writes_register(),
            Self::Optional => matches!(
                op.field_layout(InstructionField::B),
                FieldLayout::OptionalRegister
            ),
            Self::Numeric => matches!(
                op.field_layout(InstructionField::B),
                FieldLayout::NumericLocalTarget
            ),
            Self::First | Self::Second => op.traits().has(Traits::DEFINES_REGISTER_PAIR),
            Self::Fill => op.traits().has(Traits::REGISTER_FILL),
            Self::Loop(field) => matches!(op.field_layout(field), FieldLayout::LoopWindowBase),
        }
    }
}

const WRITES: [Sources<Write>; Op::COUNT] = project_sources!(Write);

/// Field outputs and a possible pair, followed by a register window.
pub struct WrittenRegisters {
    row: WideInstruction,
    sources: Sources<Write>,
    fill: core::ops::Range<u16>,
}

impl WideInstruction {
    #[inline]
    pub fn written_registers(self) -> WrittenRegisters {
        WrittenRegisters {
            row: self,
            sources: WRITES[self.op() as usize],
            fill: 0..0,
        }
    }
}

impl Instr {
    #[inline]
    pub fn written_registers(self) -> WrittenRegisters {
        self.as_wide().written_registers()
    }
}

impl Iterator for WrittenRegisters {
    type Item = Register;

    #[inline]
    fn next(&mut self) -> Option<Register> {
        let row = self.row;
        for source in self.sources.by_ref() {
            let register = match source {
                Write::Result => row.defined_register(),
                Write::Field(field) => Some(Register::from_raw(row.field_value(field))),
                Write::Optional => row.optional_register_b(),
                Write::Numeric => row
                    .numeric_local_store_target()
                    .map(|target| target.register),
                Write::First => Some(row.register_pair().0),
                Write::Second => Some(row.register_pair().1),
                Write::Fill => {
                    let window = row.register_window();
                    self.fill = register_run(window.base.raw(), window.count);
                    break;
                }
                Write::Loop(field) => {
                    self.fill =
                        register_run(row.field_value(field), crate::bytecode::LOOP_WINDOW_LEN);
                    break;
                }
            };
            if register.is_some() {
                return register;
            }
        }
        self.fill.next().map(Register::from_raw)
    }
}
