//! The lane frame's register, `this`, local and branch steps of the `Frame` trait, as inherent helpers.

use quench_runtime::staged::Arenas;
use super::*;

impl<const ACC: u8> LaneFrame<ACC> {
    #[inline(always)]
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

    #[inline(always)]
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

    #[inline(always)]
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

}
