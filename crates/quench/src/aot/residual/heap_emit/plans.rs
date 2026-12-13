//! The plans of a residual instruction (`closed::ClosedPlans`), read off the layout facts: each decoder family's plan is one
//! function, so the dispatch reads as the table of families it is, and the guards of a family keep their order.
use super::super::emit::Emitter;
use super::super::kinds::{self, Val};
use super::super::ops::{Keyed, keyed};
use quench_layers::engine::closed::ClosedPlans;
use quench_runtime::bytecode::{
    ControlFlowLayout, Decoder, ImmediateRole, Traits, WideInstruction,
};
use quench_runtime::staged::{Domain, NumberOperation};

impl Emitter<'_, '_> {
    /// The property plans of the instruction at `pc` (`closed::ClosedPlans`), read off the layout facts: a
    /// named read's place or the value the build holds for it, a named store's place or nothing to do.
    pub(in crate::aot::residual) fn plans(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        // An environment slot a capture or a shared record's local row reads or writes (`slot_plan`).
        if let Some(slot) = self.slot_plan(state, instruction)? {
            return Ok(ClosedPlans {
                slot: Some(slot),
                ..ClosedPlans::default()
            });
        }
        match instruction.op().staged() {
            Some(Decoder::Property) => self.named_access_plans(pc, state, instruction),
            Some(decoder) => self.decoded_plans(pc, state, instruction, decoder),
            None => Ok(ClosedPlans::default()),
        }
    }

    /// The plan of a named access: a field read where the instruction's immediate is a field lookup, else a field store.
    fn named_access_plans(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if instruction.op().immediate_role() == ImmediateRole::FieldLookup {
            return Ok(ClosedPlans {
                field: Some(self.field_read(pc, state, instruction)?),
                ..ClosedPlans::default()
            });
        }
        Ok(ClosedPlans {
            store: Some(self.field_store(state, instruction)?),
            ..ClosedPlans::default()
        })
    }

    /// The plan of an instruction of a decoder family other than a named access, by its family.
    fn decoded_plans(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        decoder: Decoder,
    ) -> Result<ClosedPlans, String> {
        match decoder {
            Decoder::Call => Ok(ClosedPlans {
                call: true,
                ..ClosedPlans::default()
            }),
            // A dense `switch`'s branch table over its int32 case slot (`kinds::transfer` proved it one).
            Decoder::WasmJump => Ok(ClosedPlans {
                table: true,
                ..ClosedPlans::default()
            }),
            Decoder::Generic => self.generic_plans(pc, state, instruction),
            Decoder::Value => self.value_plans(pc, state, instruction),
            Decoder::Names | Decoder::Local | Decoder::Proved => {
                self.name_plans(pc, state, instruction, decoder)
            }
            Decoder::Flow => self.flow_plans(state, instruction),
            Decoder::Literal => self.literal_plan(pc, state, instruction),
            Decoder::Element => match self.named_key(state, instruction)? {
                Some(atom) => self.keyed_plans(pc, state, instruction, atom),
                None => self.element_plan(pc, state, instruction),
            },
            _ => Ok(ClosedPlans::default()),
        }
    }

    /// The atom an indexed access's key names, where the key rule names a property of the key the build holds
    /// (`ops::keyed`); `None` for an element access.
    pub(in crate::aot::residual) fn named_key(
        &self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<u32>, String> {
        let key = match instruction.op().stores_element() {
            true => kinds::register(state, instruction.register_c())?,
            false => kinds::operand(&self.context(), state, instruction.operand_c())?,
        };
        match keyed(self.module.program, &key)? {
            Keyed::Named(atom) => Ok(Some(atom)),
            Keyed::Element | Keyed::Valued => Ok(None),
            Keyed::Unsolved => Err("an indexed access at an unsolved key".into()),
        }
    }

    /// The plan of an indexed access whose key names field `atom` (`named_key`): the named store or read of that
    /// field, which the element row reduces to (`ElementFrame::named_key`).
    fn keyed_plans(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        atom: u32,
    ) -> Result<ClosedPlans, String> {
        let named = Some(atom);
        if instruction.op().stores_element() {
            let target = kinds::register(state, instruction.register_b())?;
            let value = kinds::register(state, instruction.register_a())?;
            let store = Some(self.store_at(&target, atom, &value)?);
            return Ok(ClosedPlans {
                named,
                store,
                ..ClosedPlans::default()
            });
        }
        let field = Some(self.keyed_read(pc, state, instruction, atom)?);
        Ok(ClosedPlans {
            named,
            field,
            ..ClosedPlans::default()
        })
    }

    /// The plan of a generic operation: its number domain (or the remainder or concatenation that replaces it), and
    /// whether it is a comparison, a truncation or an absence the facts decide.
    fn generic_plans(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let number = self.number_plan(pc, state, instruction);
        if let Some(
            remainder @ NumberOperation::Remainder(
                quench_runtime::staged::numeric::RemainderOperation {
                    domain: Domain::Float64,
                    mode: quench_runtime::staged::ArithmeticMode::Canonical,
                    ..
                },
            ),
        ) = number
        {
            return self.remainder_plan(state, remainder);
        }
        if number.is_none() {
            if let Some(concat) = self.concat_plan(pc, state, instruction)? {
                return Ok(concat);
            }
        }
        // A comparison's facts decide its domain whether it branches or is a value (a boolean).
        let generic = instruction.op().control_flow_layout() == ControlFlowLayout::ConditionalJump
            || (number.is_none() && self.compares(state, instruction));
        let truncated = self.truncating(state, instruction);
        let absence = self.absence(state, instruction);
        Ok(ClosedPlans {
            generic,
            number,
            truncated,
            absence,
            ..ClosedPlans::default()
        })
    }

    /// The plan of a value's row: `this` of a function whose `this` is an object is the word the frame holds
    /// (`Homes::this`); any other value is `value_plan`'s.
    fn value_plans(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if instruction.op().traits().has(Traits::THIS_LEAF) {
            return Ok(ClosedPlans {
                this: self.kinds.this.is_pointer(),
                ..ClosedPlans::default()
            });
        }
        self.value_plan(pc, state, instruction)
    }

    /// The plan of a name's row. An environment local and a frame local are frame slots; a checked row on a slot the
    /// edge proved initialized is its plain row (the fact names its slot, so it applies to that slot's local rows alone).
    /// A literal's field definition writes the field's place, as a store does (`Operation::defined`). A read of a name
    /// no binding holds raises its ReferenceError, built here at the edge (`kinds::unbound`). A name's value is a host
    /// object or `undefined` the build holds whole (`ops::load_name`), and the async iterator of the interface's lines
    /// is the build's whole (`stdin_lines::async_iterator`): no row reads either.
    fn name_plans(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        decoder: Decoder,
    ) -> Result<ClosedPlans, String> {
        let traits = instruction.op().traits();
        match decoder {
            Decoder::Names if traits.has(Traits::OWN_FIELD_WRITE) => Ok(ClosedPlans {
                store: Some(self.field_store(state, instruction)?),
                ..ClosedPlans::default()
            }),
            Decoder::Proved if self.context().facts.run.raises_unbound(instruction) => {
                Ok(ClosedPlans {
                    unbound: Some(self.reference_error(pc, instruction.atom_index())?),
                    ..ClosedPlans::default()
                })
            }
            Decoder::Names if instruction.op().loads_name() => Ok(ClosedPlans::default()),
            Decoder::Names
                if instruction.defined_register().is_some()
                    && self
                        .after(pc)?
                        .get(usize::from(instruction.result_register()))
                        == Some(&Val::LineIterator) =>
            {
                Ok(ClosedPlans::default())
            }
            Decoder::Names | Decoder::Local => Ok(self.frame_slot_plans(instruction)),
            _ => Ok(ClosedPlans::default()),
        }
    }

    /// The plan of an environment or frame local's row: its slot is environment-local, and initialized where the edge
    /// proved it so (`bodies::initialized`); a name's cleanup is its stdin-lines cleanup (`stdin_lines::cleans`).
    fn frame_slot_plans(&self, instruction: WideInstruction) -> ClosedPlans {
        let initialized = self.module.analysis.bodies.initialized(
            self.index,
            quench_runtime::staged::window_slot(instruction.imm()),
        );
        ClosedPlans {
            environment: true,
            initialized,
            cleanup: super::super::stdin_lines::cleans(instruction),
            ..ClosedPlans::default()
        }
    }

    /// The plan of a control-flow row: an await of a step of standard input's lines resumes with its result
    /// (`stdin_lines`), and a truthiness branch on a register whose kind decides it is decided (`Operation::decided`).
    fn flow_plans(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if super::super::stdin_lines::resumes(state, instruction) {
            return Ok(ClosedPlans {
                resumes: true,
                ..ClosedPlans::default()
            });
        }
        if instruction.op().traits().has(Traits::TRUTHINESS_JUMP) {
            return Ok(ClosedPlans {
                truth: kinds::branch_truth(state, instruction)?,
                ..ClosedPlans::default()
            });
        }
        Ok(ClosedPlans::default())
    }
}
