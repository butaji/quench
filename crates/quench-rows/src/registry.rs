//! The registry: the one mutable thing the lifecycle touches. It is never reached for; the runtime passes its own
//! implementation to `lifecycle::install` and `lifecycle::invalidate`, and this crate names no VM, clock or environment.

use crate::binding::{Dep, Generation, Stamp};

/// A live entry's frame, as the registry numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameId(pub u32);

pub trait Registry {
    /// The current generation of `dependency`.
    fn generation(&self, dependency: Dep) -> Generation;
    /// Advances `dependency` to its next generation, which it returns.
    fn bump(&mut self, dependency: Dep) -> Generation;
    /// Records a new live entry that rests on `stamps`, and returns its frame.
    fn enroll(&mut self, stamps: &[Stamp]) -> FrameId;
    /// Removes and returns the live frames that rest on `dependency`: a frame is retired once, by the first change to
    /// any dependency it rests on, and no later change names it again.
    fn retire(&mut self, dependency: Dep) -> Vec<FrameId>;
}
