//! The environment window as an activation's layout (`call_activation::EntersWindow`).

use super::{EnvironmentPassed, EnvironmentShape, WindowContext, enter_environment};
use crate::staged::Stage;
use crate::staged::call_activation::EntersWindow;

/// What an environment window is entered with: its shape, what it binds and its frame context.
#[derive(Clone, Copy)]
pub struct EnvironmentEntry<W> {
    pub shape: EnvironmentShape,
    pub passed: EnvironmentPassed<W>,
    pub context: WindowContext<W>,
}

impl<S: Stage> EntersWindow<S> for EnvironmentEntry<S::Word> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn enter(self, stage: &mut S, registers: S::Word) {
        enter_environment(stage, registers, self.shape, self.passed, self.context);
    }
}
