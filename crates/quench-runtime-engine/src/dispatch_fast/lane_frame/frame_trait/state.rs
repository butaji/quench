//! The lane frame's register, `this`, local and branch steps of the `Frame` trait, as inherent helpers.

use super::*;

impl<const ACC: u8> LaneFrame<ACC> {
    #[inline]
    pub(super) fn frame_rest_view(&mut self, _stage: &mut Concrete, get: bool, fixed: usize, key: Option<Register>, ) -> Option<(u64, Boxing) > {
        let host = self.host?;
        // SAFETY: the reader was made for the lane context this frame runs in.
        let (argc, first) = unsafe { (host.kept_values)(host.cx) }?;
        // A rest view's fixed parameters are a function's (`Function::params`), a `u16`.
        let fixed = fixed as u16;
        let length = argc.saturating_sub(fixed);
        if !get {
            return Some((Value::integer(i32::from(length)).to_bits(), Boxing::Value));
        }
        // A negative index wraps past every length, so one unsigned compare bounds it.
        let index = self
            .registers
            .get(key?)
            .as_int()
            .map(|index| index as u32)
            .filter(|index| *index < u32::from(length))?;
        // SAFETY: `first` holds `argc` values, past `fixed + index`.
        Some((
            unsafe { *first.add(usize::from(fixed) + index as usize) }.to_bits(),
            Boxing::Value,
        ))
    }

    #[inline]
    pub(super) fn frame_write(&mut self, _stage: &mut Concrete, register: Register, value: u64, fact: Boxing)  {
        let value = match fact {
            Boxing::Value => Value::from_bits(value),
            // A raw result stores its double bits as they are: the next Number row of its raw pair
            // reads them as a double, and nothing else reads the register. A NaN keeps its canonical
            // form: its raw bits could fall in the boxed values' tag space.
            Boxing::Double if self.raw_result && !f64::from_bits(value).is_nan() => {
                Value::from_bits(value)
            }
            Boxing::Double => Value::number(f64::from_bits(value)),
        };
        self.registers.set(register, value);
    }

    #[inline]
    pub(super) fn frame_this(&mut self, _stage: &mut Concrete) -> u64 {
        if self.this.is_deleted()
            && let Some((context, read)) = self.frame_this
        {
            // SAFETY: the running lane's context, live for the row's step.
            return unsafe { read(context) }.unwrap_or(Value::DELETED).to_bits();
        }
        self.this.to_bits()
    }

    #[inline]
    pub(super) fn frame_truthiness(&mut self, _stage: &mut Concrete, register: Register) -> Option<bool> {
        let value = self.read_value(register);
        match value.truthiness() {
            Some(truthy) => Some(truthy),
            // A string or another cell the word leaves: its cell decides it in place, where the
            // row carries the heap (a truthiness jump's, `row_frame_of`).
            // SAFETY: the heap outlives the row's step.
            None => self
                .heap
                .map(|heap| unsafe { &*heap }.heap_cell_truthy(value)),
        }
    }

    #[inline]
    pub(super) fn frame_branch(&mut self, _stage: &mut Concrete, condition: bool) -> LaneControl {
        LaneControl::Edge(if condition {
            Edge::Target
        } else {
            Edge::Following
        })
    }

    #[inline]
    pub(super) fn frame_branch_table(&mut self, _stage: &mut Concrete, index: u64, entries: u32) -> Option<LaneControl> {
        // The selector is an int32 word, zero-extended; any selector past the cases takes the default.
        Some(LaneControl::Edge(Edge::Entry(
            (index as u32).min(entries - 1),
        )))
    }

    #[inline]
    pub(super) fn frame_load_local(&mut self, _stage: &mut Concrete, slot: u16, _miss: Option<()>, ) -> Option<(u64, Boxing) > {
        let value = match self.window {
            // SAFETY: a window record's slot is one of its function's locals, which the window holds
            // after its environment and slots words (`activate_environment_in_lane`).
            Some(window) => unsafe {
                *window.add(usize::from(super::super::WINDOW_LOCALS) + usize::from(slot))
            },
            None => {
                let (locals, len) = self.locals?;
                if usize::from(slot) >= len {
                    return None;
                }
                // SAFETY: `slot` is inside the activation's live local slots.
                unsafe { *locals.add(usize::from(slot)) }
            }
        };
        (!value.is_deleted()).then_some((value.to_bits(), Boxing::Value))
    }

    #[inline]
    pub(super) fn frame_allocate_value(&mut self, _stage: &mut Concrete, destination: Register, allocation: Allocation, _proof: ()) -> Option<u64> {
        let host = self.host?;
        // SAFETY: the maker was made for the lane context this frame runs in; a window's closure is
        // made over the window's scope, at the record's ip (`ScopeReads::closure`).
        let value = match (self.scope, &allocation) {
            (Some(scope), Allocation::Closure { .. }) => unsafe {
                (scope.closure)(
                    scope.context,
                    self.registers,
                    scope.ip,
                    scope.function,
                    scope.window,
                )
            }?,
            _ => unsafe { (host.allocate)(host.cx, self.registers, allocation) }?,
        };
        self.registers.set(destination, value);
        Some(value.to_bits())
    }

    #[inline]
    pub(super) fn frame_case_index(&mut self, _stage: &mut Concrete, source: Register, start: u32, count: u16, ) -> Option<(u64, Boxing) > {
        let cases = self.string_cases?;
        let value = self.read_value(source);
        // SAFETY: the running lane's context, and the filter the record's operand names (null where none).
        let index = unsafe {
            (cases.index)(
                cases.context,
                cases.filter,
                value,
                start as usize,
                usize::from(count),
            )
        };
        Some((Value::integer(index as i32).to_bits(), Boxing::Value))
    }

    #[inline]
    pub(super) fn frame_iterator_push(&mut self, _stage: &mut Concrete, iterator: Register, done: Register, ) -> Option<() > {
        let cleanups = self.cleanups?;
        // SAFETY: the context the cleanup stack was made for is the running lane's.
        unsafe { (cleanups.push)(cleanups.context, iterator, done) };
        Some(())
    }

    #[inline]
    pub(super) fn frame_store_local(&mut self, _stage: &mut Concrete, slot: u16, value: u64, _miss: Option<()>) -> bool {
        match self.window {
            // SAFETY: as `load_local`'s read of the window's local.
            Some(window) => unsafe {
                *window.add(usize::from(super::super::WINDOW_LOCALS) + usize::from(slot)) =
                    Value::from_bits(value)
            },
            None => {
                let Some((locals, len)) = self.locals else {
                    return false;
                };
                if usize::from(slot) >= len {
                    return false;
                }
                // SAFETY: `slot` is inside the activation's live local slots.
                unsafe { *locals.add(usize::from(slot)) = Value::from_bits(value) };
            }
        }
        true
    }

    #[inline]
    pub(super) fn frame_heap_records(&mut self, _stage: &mut Concrete) -> Option<(u64, u64, u64) > {
        // SAFETY: the running lane's heap, live for the row's step.
        let heap = unsafe { &*self.heap? }.heap_reads();
        Some((
            heap.array_record_base()? as u64,
            heap.object_record_base()? as u64,
            heap.collection_epoch(),
        ))
    }

    #[inline]
    pub(super) fn frame_vm_step(&mut self, stage: &mut Concrete, operation: CallOut, _result: Option<Register>, ) -> Option<(u64, Boxing) > {
        // A receiver's constant fields test reads one cache entry and the receiver's shape in place.
        if let CallOut::Protocol {
            step: quench_runtime::staged::Protocol::ConstantFieldsHeld { site },
            operands: [_, Some(receiver)],
        } = operation
        {
            let host = self.host?;
            let receiver = self.read_value(receiver);
            // SAFETY: the host's context is the running lane's.
            let held = unsafe { (host.constant_fields)(host.cx, receiver, site) };
            return Some((Value::boolean(held).to_bits(), Boxing::Value));
        }
        if let Some((context, binary)) = self.binary
            && let Some((left, right, operator)) = binary_call(operation)
        {
            let (left, right) = (
                self.operand_word(stage, left)?,
                self.operand_word(stage, right)?,
            );
            let (left, right) = (Value::from_bits(left), Value::from_bits(right));
            // SAFETY: the running lane's context, live for the row's step.
            return unsafe { binary(context, operator, left, right) }
                .map(|value| (value.to_bits(), Boxing::Value));
        }
        if let (CallOut::Unary { operator, value }, Some((context, _)), Some(unary)) =
            (operation, self.binary, self.unary)
        {
            let operand = self.read_value(value);
            // SAFETY: the running lane's context, live for the row's step.
            return unsafe { unary(context, operator, operand) }
                .map(|value| (value.to_bits(), Boxing::Value));
        }
        match operation {
            CallOut::Decide {
                left,
                right,
                operator,
            } => {
                let Decisions {
                    context, decide, ..
                } = self.decisions?;
                let (left, right) = (self.read_value(left), self.read_value(right));
                decide(context, operator, left, right)
                    .map(|holds| (Value::boolean(holds).to_bits(), Boxing::Value))
            }
            // A Wasm GC value step: the interpreter's own (`Vm::wasm_gc_value_step`) over the running
            // frame's registers, inlined, so a row of one opcode keeps only that opcode's arm. A trap or
            // miss, which writes nothing, is the row's miss: the general step raises it.
            // The frame carries `gc_values` only for a GC value row (`row_frame_of`), whose opcode the
            // step is instantiated for, so the test folds.
            CallOut::Protocol { step, .. }
                if let Some((context, next, gc_step)) = self.gc_values
                    && let Some(instruction) = step.wasm_instruction() =>
            {
                // SAFETY: the running lane's context and register file, live for the row's step.
                unsafe { gc_step(context.cast(), self.registers, instruction, next) }
                    .map(|value| (value.to_bits(), Boxing::Value))
            }
            CallOut::Protocol { .. } | CallOut::ForInNext { .. } | CallOut::PropertyKey { .. } => {
                let (context, step) = self.names?;
                let operands = operation.operands().fixed;
                // Element by element, not `<[_; 2]>::map`, whose closure left out of line takes the
                // frame's address and keeps every field of the frame in memory on each row entry.
                let first = match operands[0] {
                    Some(operand) => self.operand_word(stage, operand).map(Value::from_bits),
                    None => None,
                };
                let second = match operands[1] {
                    Some(operand) => self.operand_word(stage, operand).map(Value::from_bits),
                    None => None,
                };
                let operands = [first, second];
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { step(context, operation, operands) }
                    .map(|value| (value.to_bits(), Boxing::Value))
            }
            // A slot of a selectively captured environment (`environment_slot_read`).
            CallOut::LoadEnvLocal { slot } => {
                let EnvironmentReads {
                    context, slot_read, ..
                } = self.environment?;
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { slot_read(context, slot) }.map(|value| (value.to_bits(), Boxing::Value))
            }
            // A non-initializing store to a slot the frame's whole-storage write declines (`environment_slot_write`).
            CallOut::StoreEnvLocal {
                source,
                slot,
                initialize: false,
            } if self.scope.is_none() => {
                let EnvironmentReads {
                    context,
                    slot_write,
                    ..
                } = self.environment?;
                let value = self.registers.get(source);
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { slot_write(context, slot, value) }
                    .then_some((value.to_bits(), Boxing::Value))
            }
            // The clone defines no register; its word is a placeholder the row does not write.
            CallOut::CloneEnv { plan } => {
                let EnvironmentClones {
                    context,
                    window,
                    run,
                } = self.clones?;
                // SAFETY: the running lane's context and register file, live for the row's step.
                unsafe { run(context, self.registers, window, plan) }
                    .then_some((Value::UNDEFINED.to_bits(), Boxing::Value))
            }
            _ => None,
        }
    }

    #[inline]
    pub(super) fn frame_argument(&mut self, _stage: &mut Concrete, slot: u16, index: u64) -> Option<(u64, Boxing) > {
        let (context, count) = self.arguments?;
        // SAFETY: the running lane's context, live for the row's step.
        let count = unsafe { count(context, slot) }?.as_int()?;
        let index = Value::from_bits(index)
            .as_int()
            .and_then(|index| u16::try_from(index).ok())?;
        if i32::from(index) >= count {
            return None;
        }
        Some((
            self.registers.get(self.kept + index).to_bits(),
            Boxing::Value,
        ))
    }

    #[inline]
    pub(super) fn frame_arguments_binding(&mut self, _stage: &mut Concrete, slot: u16) -> Option<(u64, Boxing) > {
        let (context, binding) = self.kept_binding?;
        // SAFETY: the running lane's context and register file, live for the row's step.
        Some((
            unsafe { binding(context, self.registers, slot) }?.to_bits(),
            Boxing::Value,
        ))
    }

    #[inline]
    pub(super) fn frame_instance_of(&mut self, _stage: &mut Concrete, value: u64, constructor: u64) -> Option<bool> {
        let Decisions {
            context, instance, ..
        } = self.decisions?;
        instance(
            context,
            Value::from_bits(value),
            Value::from_bits(constructor),
        )
    }
}
