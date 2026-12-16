//! The host Immediate reference count and the latch that its zero crossings toggle.

/// The latch that holds Node's host Immediate reference. Node toggles it only when the
/// count leaves or returns to zero.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum ImmediateLatch {
    #[default]
    Released,
    Held,
}

/// Node's Immediate reference count (`kRefCount`, an aliased Uint32 that follows ref/unref
/// transitions, not the reflectable per-handle Symbol slot) and the latch its zero crossings
/// toggle. Wrapping can leave the count at zero with the latch held, so the latch is its own
/// state rather than a function of the count.
#[derive(Clone, Copy, Default)]
pub(super) struct ImmediateRefState {
    pub(super) count: u32,
    pub(super) latch: ImmediateLatch,
}

impl ImmediateRefState {
    /// Node's `incRefCount`: the count leaving zero holds the latch.
    pub(super) fn ref_up(self) -> Self {
        let latch = if self.count == 0 {
            ImmediateLatch::Held
        } else {
            self.latch
        };
        Self {
            count: self.count.wrapping_add(1),
            latch,
        }
    }

    /// Node's `decRefCount`: the count reaching zero releases the latch.
    pub(super) fn ref_down(self) -> Self {
        let count = self.count.wrapping_sub(1);
        let latch = if count == 0 {
            ImmediateLatch::Released
        } else {
            self.latch
        };
        Self { count, latch }
    }
}
