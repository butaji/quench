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
        let immediate = (self.op().immediate_role() == ImmediateRole::LocalSlot)
            .then(|| u16::try_from(self.local_slot()).ok())
            .flatten();
        let operands = InstructionField::ALL
            .iter()
            .copied()
            .filter_map(move |field| {
                let operand = Operand(self.field_value(field));
                (self.op().field_layout(field).holds_operand()
                    && operand.kind() == Some(super::super::OperandKind::Local))
                .then(|| operand.payload())
            });
        immediate
            .into_iter()
            .chain(self.numeric_local_target())
            .chain(self.local_field_base())
            .chain(operands)
    }
}
