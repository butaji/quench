//! The lane frame's register, `this`, local and branch steps of the `Frame` trait, as inherent helpers.

use super::*;

impl<const ACC: u8> LaneFrame<ACC> {
    #[inline]
    pub(super) fn frame_rest_view(
        &mut self,
        _stage: &mut Concrete,
        get: bool,
        fixed: usize,
        key: Option<Register>,
    ) -> Option<(u64, Boxing)> {
        let host = self.capabilities().host()?;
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
    pub(super) fn frame_write(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
        value: u64,
        fact: Boxing,
    ) {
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
            && let Some((context, read)) = self.capabilities().frame_this()
        {
            // SAFETY: the running lane's context, live for the row's step.
            return unsafe { read(context) }.unwrap_or(Value::DELETED).to_bits();
        }
        self.this.to_bits()
    }

    #[inline]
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

    #[inline]
    pub(super) fn frame_branch(&mut self, _stage: &mut Concrete, condition: bool) -> LaneControl {
        LaneControl::Edge(if condition {
            Edge::Target
        } else {
            Edge::Following
        })
    }

    #[inline]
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

    #[inline]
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

    #[inline]
    pub(super) fn frame_allocate_value(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        let capabilities = self.capabilities();
        let host = capabilities.host()?;
        // SAFETY: the maker was made for the lane context this frame runs in; a window's closure is
        // made over the window's scope, at the record's ip (`ScopeReads::closure`).
        let value = match (capabilities.scope(), &allocation) {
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
    pub(super) fn frame_case_index(
        &mut self,
        _stage: &mut Concrete,
        source: Register,
        start: u32,
        count: u16,
    ) -> Option<(u64, Boxing)> {
        let cases = self.capabilities().string_cases()?;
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
    pub(super) fn frame_iterator_push(
        &mut self,
        _stage: &mut Concrete,
        iterator: Register,
        done: Register,
    ) -> Option<()> {
        let cleanups = self.capabilities().cleanups()?;
        // SAFETY: the context the cleanup stack was made for is the running lane's.
        unsafe { (cleanups.push)(cleanups.context, iterator, done) };
        Some(())
    }

    #[inline]
    pub(super) fn frame_store_local(
        &mut self,
        stage: &mut Concrete,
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
                    // A frame without locals stores to the activation's environment, where the only
                    // store is the hole of a dead zone's opening (`FLAG_WINDOW_ENVIRONMENT`).
                    return self
                        .frame_environment_write(stage, slot, value, true)
                        .is_some();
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
    pub(super) fn frame_heap_records(&mut self, _stage: &mut Concrete) -> Option<(u64, u64, u64)> {
        // SAFETY: the running lane's heap, live for the row's step.
        let heap = unsafe { &*self.heap? }.heap_reads();
        Some((
            heap.array_record_base()? as u64,
            heap.object_record_base()? as u64,
            heap.collection_epoch(),
        ))
    }

    #[inline]
    pub(super) fn frame_argument(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        index: u64,
    ) -> Option<(u64, Boxing)> {
        let (context, count) = self.capabilities().arguments()?;
        // SAFETY: the running lane's context, live for the row's step.
        let count = unsafe { count(context, slot) }?.as_int()?;
        let index = Value::from_bits(index)
            .as_int()
            .and_then(|index| u16::try_from(index).ok())?;
        if i32::from(index) >= count {
            return None;
        }
        Some((
            self.registers
                .get(self.capabilities().kept() + index)
                .to_bits(),
            Boxing::Value,
        ))
    }

    #[inline]
    pub(super) fn frame_arguments_binding(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
    ) -> Option<(u64, Boxing)> {
        let (context, binding) = self.capabilities().kept_binding()?;
        // SAFETY: the running lane's context and register file, live for the row's step.
        Some((
            unsafe { binding(context, self.registers, slot) }?.to_bits(),
            Boxing::Value,
        ))
    }

    #[inline]
    pub(super) fn frame_instance_of(
        &mut self,
        _stage: &mut Concrete,
        value: u64,
        constructor: u64,
    ) -> Option<bool> {
        let Decisions {
            context, instance, ..
        } = self.capabilities().decisions()?;
        instance(
            context,
            Value::from_bits(value),
            Value::from_bits(constructor),
        )
    }
}
