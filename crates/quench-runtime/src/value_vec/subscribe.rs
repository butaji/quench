//! Slot observations a native reader relies on: the shape its receiver must hold, and the
//! value class its slot held when the code was compiled.

use super::ValueArena;
use crate::code_dependencies::{SlotDependency, self as deps, space};
use quench_rows::{Dep, Stamp};

impl ValueArena {
    /// The slot's observation and its shape's departures together (tests of both tables).
    #[cfg(test)]
    pub(crate) fn subscribe_slot(
        &mut self,
        dependency: SlotDependency,
        code: &std::rc::Rc<dyn crate::code_dependencies::DependentCode>,
    ) -> bool {
        let Some(stamps) = self.record_slot(dependency) else {
            return false;
        };
        deps::subscribe_stamps(&stamps, code)
    }

    /// The stamps of a slot's observation and its shape's departures together (tests of both tables).
    #[cfg(test)]
    fn record_slot(&self, dependency: SlotDependency) -> Option<[Stamp; 2]> {
        Some([self.record_shape(dependency.shape)?, self.record_slot_observation(dependency)?])
    }

    /// The stamp of a slot's observation, retired at the next write that widens `dependency`'s slot type, before that
    /// write lands, not at departures of its shape: native code guards the shape it embeds at each use (or depends on
    /// it, `record_shape`), and a compaction, which renumbers shape IDs, retires the code. The caller keeps the shape
    /// IDs it embeds for that retirement. `None` where the observation changed.
    pub(crate) fn record_slot_observation(&self, dependency: SlotDependency) -> Option<Stamp> {
        let owner = self.admits_slot_dependency(dependency)?;
        Some(deps::current_stamp(Dep::owner(space::SLOT, owner.raw())))
    }

    /// The slot owner `dependency` now describes, or `None` where its observation changed.
    fn admits_slot_dependency(&self, dependency: SlotDependency) -> Option<quench_edge::ShapeId> {
        let SlotDependency {
            shape,
            slot,
            ty,
            layout,
        } = dependency;
        let slot = usize::from(slot);
        let observed = self.tracked_slot(shape, slot)?;
        (observed.ty() == ty && observed.layout() == layout).then(|| self.slot_owner(shape, slot).raw())
    }
}
