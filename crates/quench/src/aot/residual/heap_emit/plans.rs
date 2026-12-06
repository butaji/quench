//! The property plans of an instruction (`ClosedPlans`): which rows of the instruction's decoder read
//! or write a place, decide a value, or take no code, read off the residual's facts.
use super::*;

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
        if instruction.op().staged() != Some(Decoder::Property) {
            return self.staged_plan(pc, state, instruction);
        }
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

    /// The plan of an instruction whose staged decoder is not a named property's (`Operation::staged`), by its decoder's row.
    fn staged_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        match instruction.op().staged() {
            Some(Decoder::Generic) => self.generic_plan(pc, state, instruction),
            Some(Decoder::Value) => self.value_row_plan(pc, state, instruction),
            Some(Decoder::Names) => self.names_plan(pc, state, instruction),
            Some(Decoder::Local) => self.environment_plan(instruction),
            Some(Decoder::Flow) => self.flow_plan(state, instruction),
            Some(Decoder::Literal) => self.literal_plan(pc, state, instruction),
            Some(Decoder::Element) => self.element_plan(pc, state, instruction),
            // A read of a name no binding holds raises its ReferenceError, built here at the edge (`kinds::unbound`).
            Some(Decoder::Proved) if kinds::raises_unbound(instruction) => {
                self.unbound_plan(pc, instruction)
            }
            decoder => Ok(decoder_plan(decoder)),
        }
    }

    /// The plan of a generic row: a number, a remainder, a concatenation, a comparison or a truncation, as its facts decide.
    fn generic_plan(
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

    /// The plan of a value row: `this` of a function whose `this` is an object, the word the frame holds (`Homes::this`),
    /// else the value's own plan.
    fn value_row_plan(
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

    /// The plan of a name's row: a literal's own field definition writes the field's place, as a store does
    /// (`Operation::defined`); a name's value the build holds whole has no row; the async iterator of standard input's
    /// lines is the build's whole (`stdin_lines::async_iterator`); any other name is an environment row.
    fn names_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if instruction.op().traits().has(Traits::OWN_FIELD_WRITE) {
            return Ok(ClosedPlans {
                store: Some(self.field_store(state, instruction)?),
                ..ClosedPlans::default()
            });
        }
        // A name's value is a host object or `undefined` the build holds whole (`ops::load_name`): no row reads it.
        if instruction.op().loads_name() || self.defines_line_iterator(pc, instruction)? {
            return Ok(ClosedPlans::default());
        }
        self.environment_plan(instruction)
    }

    /// Whether `instruction` defines the async iterator of standard input's lines (`stdin_lines::async_iterator`).
    fn defines_line_iterator(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Result<bool, String> {
        Ok(instruction.defined_register().is_some()
            && self
                .after(pc)?
                .get(usize::from(instruction.result_register()))
                == Some(&Val::LineIterator))
    }

    /// The plan of an environment-local or a frame-local row: a frame slot, checked unless the edge proved its slot
    /// initialized (the fact names its slot, so it applies to that slot's local rows alone), and a cleanup the lines'
    /// reads need (`stdin_lines::cleans`).
    fn environment_plan(&self, instruction: WideInstruction) -> Result<ClosedPlans, String> {
        let initialized = self.module.analysis.bodies.initialized(
            self.index,
            quench_runtime::staged::window_slot(instruction.imm()),
        );
        Ok(ClosedPlans {
            environment: true,
            initialized,
            cleanup: super::stdin_lines::cleans(instruction),
            ..ClosedPlans::default()
        })
    }

    /// The plan of a flow row: an await of a step of standard input's lines resumes with its result (`stdin_lines`), and a
    /// truthiness branch on a register whose kind decides it is decided (`Operation::decided`).
    fn flow_plan(
        &self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if super::stdin_lines::resumes(state, instruction) {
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

    /// The plan of a read of a name no binding holds: its ReferenceError, built at the edge (`kinds::unbound`).
    fn unbound_plan(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        Ok(ClosedPlans {
            unbound: Some(self.reference_error(pc, instruction.atom_index())?),
            ..ClosedPlans::default()
        })
    }
}

/// The plan of a decoder that has a plan of its own on no row but these: a call, and a dense `switch`'s branch table over
/// its int32 case slot (`kinds::transfer` proved it one). Every other decoder takes no code.
fn decoder_plan(decoder: Option<Decoder>) -> ClosedPlans {
    match decoder {
        Some(Decoder::Call) => ClosedPlans {
            call: true,
            ..ClosedPlans::default()
        },
        Some(Decoder::WasmJump) => ClosedPlans {
            table: true,
            ..ClosedPlans::default()
        },
        _ => ClosedPlans::default(),
    }
}
