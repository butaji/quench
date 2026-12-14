//! The exits a specialized body's leaves name, held in a fixed set of sites.

use super::*;

/// Where a specialized body's leaves went: at few exits, each once named, or scattered.
#[derive(Clone, Copy, PartialEq)]
pub enum LaneLeaves {
    Few([Option<LaneExit>; LANE_LEAVE_SITES]),
    Scattered,
}

impl LaneLeaves {
    pub const NONE: Self = Self::Few([None; LANE_LEAVE_SITES]);

    /// These and `other`'s exits together.
    #[inline]
    pub fn union(self, other: Self) -> Self {
        match other {
            Self::Scattered => Self::Scattered,
            Self::Few(_) => other.exits().fold(self, Self::with),
        }
    }

    /// Replanning needs a new named site. An overflowing set cannot supply a plan's sites.
    pub fn refined_by(self, observed: Self) -> Option<Self> {
        let next = self.union(observed);
        (next != Self::Scattered && next != self).then_some(next)
    }
}

impl LaneLeaves {
    #[inline]
    pub fn with(self, exit: LaneExit) -> Self {
        let Self::Few(mut exits) = self else {
            return self;
        };
        if exits.contains(&Some(exit)) {
            return self;
        }
        match exits.iter_mut().find(|slot| slot.is_none()) {
            Some(slot) => {
                *slot = Some(exit);
                Self::Few(exits)
            }
            None => Self::Scattered,
        }
    }

    /// The exits these name: none where scattered.
    #[inline]
    pub fn exits(&self) -> impl Iterator<Item = LaneExit> + '_ {
        let exits: &[_] = match self {
            Self::Few(exits) => exits,
            Self::Scattered => &[],
        };
        exits.iter().flatten().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replanning_requires_new_representable_evidence() {
        let first = LaneLeaves::NONE.with(LaneExit::At(1));
        let both = first.with(LaneExit::At(2));
        let reversed = LaneLeaves::NONE.with(LaneExit::At(2)).with(LaneExit::At(1));
        assert!(first.refined_by(reversed) == Some(both));
        assert!(both.refined_by(reversed).is_none());
        assert!(both.refined_by(LaneLeaves::NONE).is_none());
        assert!(both.refined_by(LaneLeaves::Scattered).is_none());
        assert!(LaneLeaves::Scattered.refined_by(first).is_none());
    }

    #[test]
    fn overflow_survives_merging_in_either_order() {
        let full = (0..LANE_LEAVE_SITES)
            .map(LaneExit::At)
            .fold(LaneLeaves::NONE, LaneLeaves::with);
        let one = LaneLeaves::NONE.with(LaneExit::At(LANE_LEAVE_SITES));
        let overflow = full.union(one);
        assert!(overflow == LaneLeaves::Scattered);
        assert!(full.refined_by(one).is_none());
        assert!(full.union(overflow) == overflow);
        assert!(overflow.union(full) == overflow);
        assert!(LaneLeaves::NONE.union(overflow) == overflow);
    }
}
