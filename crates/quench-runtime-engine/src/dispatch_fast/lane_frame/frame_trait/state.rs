//! The lane frame's register, `this`, local and branch steps of the `Frame` trait, as inherent helpers.

use quench_runtime::staged::Arenas;
use super::*;

impl<const ACC: u8> LaneFrame<ACC> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_rest_view(
        &mut self,
        _stage: &mut Concrete<Arenas>,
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_write(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
        value: u64,
        fact: Boxing,
    ) {
        self.registers
            .set(register, fact.boxed(value, self.raw_result));
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_this(&mut self, _stage: &mut Concrete<Arenas>) -> u64 {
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_truthiness(
        &mut self,
        _stage: &mut Concrete<Arenas>,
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_branch(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> LaneControl {
        LaneControl::branch(condition)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_branch_table(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        index: u64,
        entries: u32,
    ) -> Option<LaneControl> {
        // The selector is an int32 word, zero-extended; any selector past the cases takes the default.
        Some(LaneControl::Edge(Edge::Entry(
            (index as u32).min(entries - 1),
        )))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_load_local(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        slot: u16,
        _miss: Option<()>,
    ) -> Option<(u64, Boxing)> {
        // SAFETY: `local_slot` addresses a live local of the running activation.
        let value = unsafe { *self.local_slot(slot)? };
        (!value.is_deleted()).then_some((value.to_bits(), Boxing::Value))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_allocate_value(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        let host = self.host?;
        // SAFETY: the maker was made for the lane context this frame runs in, and the scope was read for
        // the record's ip (`ScopeReads::closure`).
        let value =
            unsafe { allocation_value(self.scope, host.cx, self.registers, allocation) }?;
        self.registers.set(destination, value);
        Some(value.to_bits())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_case_index(
        &mut self,
        _stage: &mut Concrete<Arenas>,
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_iterator_push(
        &mut self,
        _stage: &mut Concrete<Arenas>,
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_store_local(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        slot: u16,
        value: u64,
        _miss: Option<()>,
    ) -> bool {
        let Some(local) = self.local_slot(slot) else {
            return false;
        };
        // SAFETY: as `frame_load_local`'s read of the same local.
        unsafe { *local = Value::from_bits(value) };
        true
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_for_in_valid_flags(&mut self, _stage: &mut Concrete<Arenas>) -> Option<u64> {
        self.heap?;
        Some(quench_runtime::tier_surface::for_in_valid_base())
    }

    /// Reads a function's `arguments.length`: window activations answer their own count (`FLAG_WINDOW`),
    /// proved keeping activations read without lookup (`FLAG_SET`), others resolve from the slot.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) unsafe fn read_arguments_count(
        cx: *mut LaneContext,
        flag: u8,
        slot: u16,
    ) -> Option<Value> {
        unsafe {
            if flag == FLAG_WINDOW {
                crate::dispatch_fast::window_arguments_count(cx, slot)
            } else if flag == FLAG_SET {
                crate::dispatch_fast::arguments_count::<true>(cx, slot)
            } else {
                crate::dispatch_fast::arguments_count::<false>(cx, slot)
            }
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_argument(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        slot: u16,
        index: u64,
    ) -> Option<(u64, Boxing)> {
        let (cx, flag) = self.arguments?;
        let index = Value::from_bits(index)
            .as_int()
            .and_then(|index| u16::try_from(index).ok())?;
        // A frame run's values are its frame's, never after its registers (`frame_argument_at`).
        // SAFETY: the running lane's context, live for the row's step.
        if unsafe { (*cx).registers }.env().is_deleted() {
            let read = unsafe { crate::dispatch_fast::frame_argument_at(cx, slot, index) }?;
            return Some((read.to_bits(), Boxing::Value));
        }
        // SAFETY: the running lane's context, live for the row's step.
        let count = unsafe { Self::read_arguments_count(cx, flag, slot) }?.as_int()?;
        if i32::from(index) >= count {
            return None;
        }
        Some((
            self.registers.get(Register::from_raw(self.kept + index)).to_bits(),
            Boxing::Value,
        ))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_arguments_binding(
        &mut self,
        _stage: &mut Concrete<Arenas>,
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_instance_of(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        value: u64,
        constructor: u64,
    ) -> Option<bool> {
        self.decisions?
            .instance(Value::from_bits(value), Value::from_bits(constructor))
    }
}
