//! Plain frame slots as Cranelift SSA variables. A slot needs no entry
//! value only if the bytecode's definite-initialization analysis proves it.
//! Cranelift joins the definitions at branches and loop headers.
use super::{Builder, Rep, Variable, ir};
use quench_runtime::bytecode::{Function, Initialized, ResidualProgram};

pub struct Locals {
    pub(super) backings: super::views::Backings,
    written: Initialized,
    variables: Vec<Option<(Variable, Rep)>>,
}

impl Locals {
    pub fn new(program: &ResidualProgram, function: &Function) -> Self {
        Self {
            written: function.written_frame_slots(program),
            variables: Vec::new(),
            backings: Default::default(),
        }
    }

    /// Only a checked access to this exact slot may consume its proof.
    pub(super) fn initialized(
        &self,
        instruction: quench_runtime::bytecode::WideInstruction,
    ) -> Option<quench_runtime::bytecode::InitializedSlot> {
        use quench_runtime::bytecode::ImmediateRole;
        if instruction.op().immediate_role() != ImmediateRole::LocalSlot {
            return None;
        }
        self.written.slot(u16::try_from(instruction.local_slot()).ok()?)
    }

    pub(super) fn load(&self, builder: &mut Builder<'_>, slot: u16) -> Option<(ir::Value, Rep)> {
        let (variable, rep) = (*self.variables.get(usize::from(slot))?)?;
        Some((builder.use_var(variable), rep))
    }

    /// Declare on the first store. If no declaration precedes a load in
    /// emission order or two stores disagree on representation, decline.
    pub(super) fn store(
        &mut self,
        builder: &mut Builder<'_>,
        slot: u16,
        (word, rep): (ir::Value, Rep),
    ) -> Option<ir::Value> {
        let index = usize::from(self.written.slot(slot)?.index());
        if rep == Rep::Static {
            return None;
        }
        if self.variables.len() <= index {
            self.variables.resize(index + 1, None);
        }
        let (variable, held) = *self.variables[index].get_or_insert_with(|| {
            let ty = builder.func().dfg.value_type(word);
            (builder.declare_var(ty), rep)
        });
        if held != rep {
            return None;
        }
        builder.def_var(variable, word);
        Some(word)
    }
}
