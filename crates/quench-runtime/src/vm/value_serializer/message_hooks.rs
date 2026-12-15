//! Embedder message hooks: a message's host objects and shared buffers, by index.

use super::*;
use crate::heap::BufferState;

/// Hooks for messages within and between agents (Node's messaging delegate): host
/// objects are the message's transferables by index, shared buffers its shared blocks.
pub(super) struct MessageHooks {
    pub(super) host_objects: Vec<Value>,
    pub(super) shared: Vec<Arc<SharedBacking>>,
}

impl WriteHooks for MessageHooks {
    fn write_host_object(
        &mut self,
        vm: &mut Vm,
        program: &ResidualProgram,
        output: &WireOutput,
        object: Value,
    ) -> Result<Option<Value>, JsError> {
        if let Some(index) = self.host_objects.iter().position(|host| *host == object) {
            write_uint32(output, index as u32);
            return Ok(None);
        }
        let transfer_required = vm.heap.object_record(object).is_some()
            && vm.heap.object_structured_serialization(object)
                == crate::heap::StructuredSerialization::TransferRequired;
        Err(vm.data_clone_error(
            program,
            if transfer_required {
                "Object that needs transfer was found in message but not listed in transferList"
            } else {
                "Cannot clone object of unsupported type."
            },
        ))
    }

    fn shared_array_buffer_id(
        &mut self,
        vm: &mut Vm,
        _: &ResidualProgram,
        buffer: Value,
    ) -> Result<u32, JsError> {
        let Some(Cell::ArrayBuffer { bytes, .. }) = vm.heap.get(buffer) else {
            unreachable!("a shared buffer remains an ArrayBuffer");
        };
        let backing = bytes
            .shared_backing()
            .expect("shared buffers own a shared backing");
        if let Some(index) = self
            .shared
            .iter()
            .position(|shared| Arc::ptr_eq(shared, &backing))
        {
            return Ok(index as u32);
        }
        self.shared.push(backing);
        Ok(self.shared.len() as u32 - 1)
    }

    fn data_clone_error(
        &mut self,
        vm: &mut Vm,
        program: &ResidualProgram,
        message: &str,
    ) -> JsError {
        vm.data_clone_error(program, message)
    }
}

impl ReadHooks for MessageHooks {
    fn read_host_object(
        &mut self,
        _: &mut Vm,
        _: &ResidualProgram,
        input: &SharedWireInput,
    ) -> Result<HostObjectRead<Value>, JsError> {
        let index = input.borrow_mut().read_uint32();
        let object = index
            .and_then(|index| self.host_objects.get(index as usize).copied())
            .unwrap_or(Value::UNDEFINED);
        Ok(HostObjectRead::Object(object))
    }

    fn shared_array_buffer(
        &mut self,
        vm: &mut Vm,
        _: &ResidualProgram,
        id: u32,
    ) -> Result<Value, JsError> {
        Ok(match self.shared.get(id as usize) {
            Some(backing) => {
                let backing = backing.clone_for_agent();
                let (maximum, growable) = (backing.maximum(), backing.growable());
                let bytes = crate::heap::BufferBytes::from_shared(backing);
                let state = BufferState::new(true, growable.then_some(maximum));
                vm.new_array_buffer_cell(bytes, state)
            }
            None => Value::UNDEFINED,
        })
    }
}
