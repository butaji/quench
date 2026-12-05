//! The type-erased compiles a core record holds until they install: a lane body's and a loop region's.

use super::*;

/// The lane body compile a core record holds type-erased (`LaneBody::Compiling`, `LoopBody::Compiling`).
#[inline]
pub(crate) fn pending_lane(pending: Box<dyn std::any::Any>) -> Box<PendingLaneMethod> {
    pending
        .downcast()
        .unwrap_or_else(|_| unreachable!("a lane body compile is a `PendingLaneMethod`"))
}

/// `pending_lane`, borrowed.
#[inline]
pub(crate) fn pending_lane_ref(pending: &dyn std::any::Any) -> &PendingLaneMethod {
    pending
        .downcast_ref()
        .unwrap_or_else(|| unreachable!("a lane body compile is a `PendingLaneMethod`"))
}

/// The loop region compile a core record holds type-erased (`LoopTier::pending`).
#[inline]
pub(crate) fn pending_osr(pending: Box<dyn std::any::Any>) -> Box<PendingOsrRegion> {
    pending
        .downcast()
        .unwrap_or_else(|_| unreachable!("a loop region compile is a `PendingOsrRegion`"))
}

/// `pending_osr`, borrowed.
#[inline]
pub(crate) fn pending_osr_ref(pending: &dyn std::any::Any) -> &PendingOsrRegion {
    pending
        .downcast_ref()
        .unwrap_or_else(|| unreachable!("a loop region compile is a `PendingOsrRegion`"))
}
