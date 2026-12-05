//! The plans one instruction's row reads (`closed::ClosedPlans`), read off the layout facts: each decoder's meaning
//! chooses the plan, and a named access of a field is a read's place or a store's (`plans`).

use super::super::stdin_lines;
use super::*;

impl Emitter<'_, '_> {
    /// The plans of the instruction at `pc` (`closed::ClosedPlans`), read off the layout facts: a named read's
    /// place or the value the build holds for it, a named store's place or nothing to do.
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
            Some(Decoder::Property) => self.property_plan(pc, state, instruction),
            staged => self.decoder_plan(pc, state, instruction, staged),
        }
    }

    /// A named access of an object's field: the read's place (`field_read`), or the store's (`field_store`).
    fn property_plan(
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

    /// The plan of an instruction that is no property access, by its decoder's meaning.
    fn decoder_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        staged: Option<Decoder>,
    ) -> Result<ClosedPlans, String> {
        match staged {
            Some(Decoder::Call) => Ok(ClosedPlans {
                call: true,
                ..ClosedPlans::default()
            }),
            // A dense `switch`'s branch table over its int32 case slot (`kinds::transfer` proved it one).
            Some(Decoder::WasmJump) => Ok(ClosedPlans {
                table: true,
                ..ClosedPlans::default()
            }),
            Some(Decoder::Generic) => self.generic_plan(pc, state, instruction),
            Some(Decoder::Value) => self.value_site_plan(pc, state, instruction),
            Some(Decoder::Literal) => self.literal_plan(pc, state, instruction),
            Some(Decoder::Element) => self.element_plan(pc, state, instruction),
            staged => self.name_plan(pc, state, instruction, staged),
        }
    }

    /// The plan of a name, a local, an unbound read or a branch's truth, by its decoder.
    fn name_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        staged: Option<Decoder>,
    ) -> Result<ClosedPlans, String> {
        match staged {
            Some(Decoder::Names) => self.names_plan(pc, state, instruction),
            Some(Decoder::Local) => Ok(self.environment_plan(instruction)),
            // A read of a name no binding holds raises its ReferenceError, built here at the edge (`kinds::unbound`).
            Some(Decoder::Proved) if kinds::raises_unbound(instruction) => Ok(ClosedPlans {
                unbound: Some(self.reference_error(pc, instruction.atom_index())?),
                ..ClosedPlans::default()
            }),
            Some(Decoder::Flow) => flow_plan(state, instruction),
            _ => Ok(ClosedPlans::default()),
        }
    }

    /// The plan of a name's row: a literal's own field definition writes the field's place; a name whose value the
    /// build holds whole, and an interface's async iterator, need no row; any other name is an environment local.
    fn names_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        // A literal's field definition writes the field's place, as a store does (`Operation::defined`).
        if instruction.op().traits().has(Traits::OWN_FIELD_WRITE) {
            return Ok(ClosedPlans {
                store: Some(self.field_store(state, instruction)?),
                ..ClosedPlans::default()
            });
        }
        // A name's value is a host object or `undefined` the build holds whole (`ops::load_name`): no row reads it.
        if instruction.op().loads_name() {
            return Ok(ClosedPlans::default());
        }
        // The async iterator of the interface's lines is the build's whole (`stdin_lines::async_iterator`).
        if instruction.defined_register().is_some()
            && self
                .after(pc)?
                .get(usize::from(instruction.result_register()))
                == Some(&Val::LineIterator)
        {
            return Ok(ClosedPlans::default());
        }
        Ok(self.environment_plan(instruction))
    }

    /// The plan of an environment or frame local: whether the slot is proved initialized, and whether the row cleans
    /// the line it ends (`stdin_lines::cleans`).
    fn environment_plan(&self, instruction: WideInstruction) -> ClosedPlans {
        let initialized = self.module.analysis.bodies.initialized(
            self.index,
            quench_runtime::staged::window_slot(instruction.imm()),
        );
        ClosedPlans {
            environment: true,
            initialized,
            cleanup: stdin_lines::cleans(instruction),
            ..ClosedPlans::default()
        }
    }

    /// The plan of a value's row: `this` of a function whose `this` is an object is the word the frame holds
    /// (`Homes::this`); any other value has its own plan (`value_plan`).
    fn value_site_plan(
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

    /// The plan of a generic operator: its number, concatenation, comparison, truncation and absence facts, which
    /// the row reads (`number_plan`, `concat_plan`, `compares`).
    fn generic_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let number = self.number_plan(pc, state, instruction);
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
}

/// The plan of a branch: an await of standard input's lines resumes with its result (`stdin_lines`), and a truthiness
/// branch on a register whose kind decides it is decided (`Operation::decided`).
fn flow_plan(state: &[Val], instruction: WideInstruction) -> Result<ClosedPlans, String> {
    if stdin_lines::resumes(state, instruction) {
        return Ok(ClosedPlans {
            resumes: true,
            ..ClosedPlans::default()
        });
    }
    if instruction.op().traits().has(Traits::TRUTHINESS_JUMP) {
        return Ok(ClosedPlans {
            truth: kinds::register(state, instruction.register_a())?.truth(),
            ..ClosedPlans::default()
        });
    }
    Ok(ClosedPlans::default())
}
