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

    /// The exits these name: none where scattered.
    #[inline]
    pub fn exits(&self) -> impl Iterator<Item = LaneExit> + '_ {
        let exits: &[_] = match self {
            Self::Few(exits) => exits,
            Self::Scattered => &[],
        };
        exits.iter().flatten().copied()
    }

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reporting_a_site_twice_does_not_consume_a_slot() {
        let first = LaneLeaves::NONE.with(LaneExit::At(1));
        assert!(first.with(LaneExit::At(1)) == first);
        assert!(first.with(LaneExit::At(2)) != first);
    }

    #[test]
    fn overflow_stays_scattered_for_the_rest_of_the_body() {
        let full = (0..LANE_LEAVE_SITES)
            .map(LaneExit::At)
            .fold(LaneLeaves::NONE, LaneLeaves::with);
        assert!(full != LaneLeaves::Scattered);
        let overflow = full.with(LaneExit::At(LANE_LEAVE_SITES));
        assert!(overflow == LaneLeaves::Scattered);
        assert!(overflow.with(LaneExit::At(0)) == overflow);
    }
}
