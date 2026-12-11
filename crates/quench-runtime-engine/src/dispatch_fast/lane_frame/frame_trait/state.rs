//! The lane frame's register, `this`, local and branch steps of the `Frame` trait, as inherent helpers.

use super::*;

impl<const ACC: u8> LaneFrame<ACC> {
    #[inline(always)]
    pub(super) fn frame_rest_view(
        &mut self,
        _stage: &mut Concrete,
        get: bool,
        fixed: usize,
        key: Option<Register>,
    ) -> Option<(u64, Boxing)> {
        let host = self.host?;
        // SAFETY: the context is the running lane's.
        let (argc, first) = unsafe { kept_values(host.cx) }?;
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

    #[inline(always)]
    pub(super) fn frame_write(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
        value: u64,
        fact: Boxing,
    ) {
        self.registers
            .set(register, fact.boxed(value, self.raw_result));
    }

    #[inline(always)]
    pub(super) fn frame_this(&mut self, _stage: &mut Concrete) -> u64 {
        if self.this.is_deleted()
            && let Some(cx) = self.frame_this
        {
            let frame = unsafe { &vm(cx).frames[(*cx).frame()] };
            return if frame.fixed_this {
                frame.this
            } else {
                Value::DELETED
            }
            .to_bits();
        }
        self.this.to_bits()
    }

    #[inline(always)]
    pub(super) fn frame_truthiness(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
    ) -> Option<bool> {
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

    #[inline(always)]
    pub(super) fn frame_branch(&mut self, _stage: &mut Concrete, condition: bool) -> LaneControl {
        LaneControl::branch(condition)
    }

    #[inline(always)]
    pub(super) fn frame_branch_table(
        &mut self,
        _stage: &mut Concrete,
        index: u64,
        entries: u32,
    ) -> Option<LaneControl> {
        // The selector is an int32 word, zero-extended; any selector past the cases takes the default.
        Some(LaneControl::Edge(Edge::Entry(
            (index as u32).min(entries - 1),
        )))
    }

    #[inline(always)]
    pub(super) fn frame_load_local(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        _miss: Option<()>,
    ) -> Option<(u64, Boxing)> {
        let value = match self.window {
            // SAFETY: a window record's slot is one of its function's locals, which the window holds
            // after its environment and slots words (`activate_environment_in_lane`).
            Some(window) => unsafe {
                *window.add(usize::from(crate::dispatch_fast::WINDOW_LOCALS) + usize::from(slot))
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

    #[inline(always)]
    pub(super) fn frame_allocate_value(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        let host = self.host?;
        // SAFETY: the maker was made for the lane context this frame runs in; a window's closure is
        // made over the window's scope, at the record's ip (`ScopeReads::closure`).
        let value = match (self.scope, &allocation) {
            (Some(scope), Allocation::Closure { .. }) => unsafe {
                if scope.window_closure {
                    crate::dispatch_fast::window_closure_into(
                        scope.context,
                        self.registers,
                        scope.ip,
                        scope.function,
                        scope.window,
                    )
                } else {
                    crate::dispatch_fast::scoped_names::scoped_closure_into(
                        scope.context,
                        self.registers,
                        scope.ip,
                        scope.function,
                        scope.window,
                    )
                }
            }?,
            _ => unsafe {
                super::super::lane_values::allocation_in_lane(host.cx, self.registers, allocation)
            }?,
        };
        self.registers.set(destination, value);
        Some(value.to_bits())
    }

    #[inline(always)]
    pub(super) fn frame_case_index(
        &mut self,
        _stage: &mut Concrete,
        source: Register,
        start: u32,
        count: u16,
    ) -> Option<(u64, Boxing)> {
        let cases = self.string_cases?;
        let value = self.read_value(source);
        // SAFETY: the running lane's context, and the filter the record's operand names (null where none).
        let index = unsafe {
            crate::dispatch_fast::string_case_filter::case_index_in_lane(
                cases.context,
                cases.filter,
                value,
                start as usize,
                usize::from(count),
            )
        };
        Some((Value::integer(index as i32).to_bits(), Boxing::Value))
    }

    #[inline(always)]
    pub(super) fn frame_iterator_push(
        &mut self,
        _stage: &mut Concrete,
        iterator: Register,
        done: Register,
    ) -> Option<()> {
        let cleanups = self.cleanups?;
        // SAFETY: the context the cleanup stack was made for is the running lane's.
        unsafe {
            super::super::string_types::iterator_push_in_lane(cleanups.context, iterator, done)
        };
        Some(())
    }

    #[inline(always)]
    pub(super) fn frame_store_local(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        value: u64,
        _miss: Option<()>,
    ) -> bool {
        match self.window {
            // SAFETY: as `load_local`'s read of the window's local.
            Some(window) => unsafe {
                *window.add(usize::from(crate::dispatch_fast::WINDOW_LOCALS) + usize::from(slot)) =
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

    #[inline(always)]
    pub(super) fn frame_heap_records(&mut self, _stage: &mut Concrete) -> Option<(u64, u64, u64)> {
        // SAFETY: the running lane's heap, live for the row's step.
        let heap = unsafe { &*self.heap? }.heap_reads();
        Some((
            heap.array_record_base()? as u64,
            heap.object_record_base()? as u64,
            heap.collection_epoch(),
        ))
    }

    /// Reads a function's `arguments.length`: window activations answer their own count (`FLAG_WINDOW`),
    /// proved keeping activations read without lookup (`FLAG_SET`), others resolve from the slot.
    #[inline(always)]
    pub(super) unsafe fn read_arguments_count(
        cx: *mut LaneContext,
        flag: u8,
        slot: u16,
    ) -> Option<Value> {
        unsafe {
            if flag == FLAG_WINDOW {
                crate::dispatch_fast::window_arguments_count(cx)
            } else if flag == FLAG_SET {
                crate::dispatch_fast::arguments_count::<true>(cx, slot)
            } else {
                crate::dispatch_fast::arguments_count::<false>(cx, slot)
            }
        }
    }

    #[inline(always)]
    pub(super) fn frame_argument(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        index: u64,
    ) -> Option<(u64, Boxing)> {
        let (cx, flag) = self.arguments?;
        // SAFETY: the running lane's context, live for the row's step.
        let count = unsafe { Self::read_arguments_count(cx, flag, slot) }?.as_int()?;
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

    #[inline(always)]
    pub(super) fn frame_arguments_binding(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
    ) -> Option<(u64, Boxing)> {
        let (cx, object) = self.kept_binding?;
        // SAFETY: the running lane's context and register file, live for the row's step.
        let value = unsafe {
            if object {
                crate::dispatch_fast::kept_arguments_binding::<true>(cx, self.registers, slot)
            } else {
                crate::dispatch_fast::kept_arguments_binding::<false>(cx, self.registers, slot)
            }
        }?;
        Some((value.to_bits(), Boxing::Value))
    }

    #[inline(always)]
    pub(super) fn frame_instance_of(
        &mut self,
        _stage: &mut Concrete,
        value: u64,
        constructor: u64,
    ) -> Option<bool> {
        self.decisions?
            .instance(Value::from_bits(value), Value::from_bits(constructor))
    }
}
