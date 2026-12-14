//! When and how a lane stack grows.

use super::*;
use crate::ext_traits::*;

/// How much a full lane stack grows by: it doubles, so its size follows the deepest window
/// and activation count a lane has needed in amortized constant time.
const LANE_STACK_GROWTH: usize = 2;

/// Which of a lane stack's two arrays lacks room: (values, activations).
#[derive(Clone, Copy)]
pub(crate) struct LaneStackFull(bool, bool);

#[quench_macros::ext(LaneStackOps4)]
impl LaneStack {
    /// Which arrays lack room for a window of `room` values and one more activation.
    pub(crate) fn full(&self, room: usize) -> LaneStackFull {
        LaneStackFull(
            self.values.room() < room,
            // Every frame counts against the records' capacity, headers too (`spill_plain`).
            self.activation_count() >= self.frame_capacity(),
        )
    }

    /// Makes room for `additional` more values in place, rebasing every address that names them
    /// (`rebase_after_grow`), so the running lane goes on where it was. Only the windows the values
    /// hold move: a window in another register file stays.
    pub(crate) fn reserve_values(&mut self, cx: *mut LaneContext, additional: usize) {
        let before = self.values.span();
        if !self.values.reserve(additional) {
            return;
        }
        let after = self.values.as_ptr().addr();
        self.rebase_after_grow(cx, |address| {
            if before.contains(&address) {
                address.wrapping_sub(before.start).wrapping_add(after)
            } else {
                address
            }
        });
    }

    /// The one rebase after the values moved, which `moved` describes (it maps an old address into
    /// the values to its new one and keeps any other). It re-points each activation's window, the
    /// plain headers' (`relocate_plain`: the trampolines' and array steps' caller registers too),
    /// the running lane's registers and the VM's active registers, and forgets the environment walks
    /// the lane found. A window is an address, and only this moves it: the activations and the
    /// lane's frame state keep their values under the new addresses.
    fn rebase_after_grow(&mut self, cx: *mut LaneContext, moved: impl Fn(usize) -> usize) {
        for activation in self.records_mut().iter_mut() {
            activation.window = moved(activation.window);
        }
        self.relocate_plain(&moved);
        // SAFETY: `cx` is the running lane's context, and its VM is the one holding this stack.
        unsafe {
            let registers = (*cx).registers.0;
            (*cx).registers = Registers(std::ptr::with_exposed_provenance_mut(
                moved(registers.expose_provenance()),
            ));
            let vm = (*cx).vm;
            let active = std::ptr::addr_of_mut!((*vm).active.registers);
            *active = std::ptr::with_exposed_provenance_mut(moved((*active).expose_provenance()));
            forget_environment_walks(&mut (*cx).walks);
        }
    }

    /// Makes room in place for a window of `room` values and one activation, then refreshes the
    /// activation limit the admissions read. A caller holding registers of the lane re-reads them
    /// after (`rebase_after_grow`).
    pub(crate) fn make_room(&mut self, cx: *mut LaneContext, room: usize) {
        let full = self.full(room);
        self.grow(cx, full, room);
        self.refresh_activation_limit();
    }

    /// Grows the arrays `full` names; only a lack of room grows the stack.
    pub(crate) fn grow(&mut self, cx: *mut LaneContext, full: LaneStackFull, room: usize) {
        if full.0 {
            self.reserve_values(cx, (LANE_STACK_GROWTH * self.values.capacity()).max(room));
        }
        if full.1 {
            let capacity = self.frame_capacity();
            self.records_mut()
                .reserve((LANE_STACK_GROWTH * capacity).max(1));
        }
    }
}
