use super::*;

impl Vm {
    pub(super) fn mapped_argument_load(
        &self,
        p: &ResidualProgram,
        owner: VarOwner,
        slot: usize,
        fallback: Value,
    ) -> Value {
        let function = &p.function(self.owner_view(owner).function() as usize);
        let Some(argument_slot) = mapped_arguments_slot(function, slot) else {
            return fallback;
        };
        let arguments = self
            .owner_binding(p, owner, argument_slot)
            .unwrap_or(Value::UNDEFINED);
        let Some(index) = self.mapped_argument_index(arguments, slot) else {
            return fallback;
        };
        self.core
            .heap
            .array_elements(arguments)
            .and_then(|elements| elements.get(index))
            .filter(|value| !value.is_deleted())
            .unwrap_or(fallback)
    }

    pub(super) fn mapped_argument_store(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        slot: usize,
        value: Value,
    ) {
        let function = &p.function(self.owner_view(owner).function() as usize);
        let Some(argument_slot) = mapped_arguments_slot(function, slot) else {
            return;
        };
        let arguments = self
            .owner_binding(p, owner, argument_slot)
            .unwrap_or(Value::UNDEFINED);
        self.store_mapped_argument(arguments, slot, value);
    }

    pub(super) fn store_environment_mapped_argument(
        &mut self,
        p: &ResidualProgram,
        function: u32,
        environment: Value,
        slot: usize,
        value: Value,
    ) {
        let function = &p.function(function as usize);
        let Some(argument_slot) = mapped_arguments_slot(function, slot) else {
            return;
        };
        if !function.local_slot_uses_environment(argument_slot) {
            return;
        }
        let arguments = self
            .heap
            .environment_slot(environment, argument_slot)
            .unwrap_or(Value::UNDEFINED);
        self.store_mapped_argument(arguments, slot, value);
    }

    fn mapped_argument_index(&self, arguments: Value, slot: usize) -> Option<usize> {
        self.object_data(arguments)
            .and_then(|object| object.mapped_argument_slot(slot))
    }

    pub fn store_mapped_argument(&mut self, arguments: Value, slot: usize, value: Value) {
        let Some(index) = self.mapped_argument_index(arguments, slot) else {
            return;
        };
        let _ = self.set_array_element(arguments, index, value);
    }

    pub(super) fn sync_mapped_argument(&mut self, object: Value, index: usize, value: Value) {
        let slot = self
            .object_data(object)
            .and_then(|object| object.mapped_argument_slot(index));
        self.sync_mapped_argument_slot(object, slot, value);
    }

    pub(super) fn sync_mapped_argument_slot(
        &mut self,
        object: Value,
        slot: Option<usize>,
        value: Value,
    ) {
        let Some(slot) = slot else {
            return;
        };
        // The mapping belongs to the one activation whose `arguments` binding holds this object.
        // Writes almost always come from that activation or its callees, so search inward-out.
        let Some(owner) = self
            .frames
            .iter()
            .rposition(|frame| self.frame_owns_arguments(frame, object))
        else {
            // A suspended function's lane activation holds the parameters in its window.
            let home = self
                .programs
                .residual(self.program_state.active_program)
                .and_then(|code| {
                    self.lanes
                        .lane_stack
                        .window_parameter(&self.core.heap, code, object, slot)
                });
            if let Some(home) = home {
                home.write(self, value);
            }
            return;
        };
        if self.call_stack.frames[owner].captured {
            if let Some(target) = self
                .core
                .heap
                .environment_slot_mut(self.call_stack.frames[owner].env, slot)
            {
                *target = value;
            }
        } else if let Some(target) = self.call_stack.frames[owner].locals.get_mut(slot) {
            *target = value;
        }
    }

    fn frame_owns_arguments(&self, frame: &Frame, object: Value) -> bool {
        let Some(function) = self
            .programs
            .residual(frame.program)
            .and_then(|program| program.function_get(frame.function as usize))
        else {
            return false;
        };
        let Some(slot) = function.arguments_slot.map(usize::from) else {
            return false;
        };
        if frame.captured {
            function.local_slot_uses_environment(slot)
                && self.core.heap.environment_slot(frame.env, slot) == Some(object)
        } else {
            frame.locals.get(slot) == Some(&object)
        }
    }

    pub(super) fn unmap_argument_index(&mut self, object: Value, index: usize) {
        if let Some(mapping) = self
            .object_data_mut(object)
            .and_then(Object::arguments_map_mut)
        {
            mapping.remove(index);
        }
    }
}

/// How many leading arguments of a call of `function` alias its parameters.
pub fn mapped_argument_count(function: &crate::bytecode::Function, args_len: usize) -> usize {
    usize::from(function.params.min(args_len as u16))
}

pub fn mapped_arguments_slot(
    function: &crate::bytecode::Function,
    parameter: usize,
) -> Option<usize> {
    let slot = function.arguments_slot?;
    (function.arguments_alias_parameters() && parameter < usize::from(function.params))
        .then_some(usize::from(slot))
}
