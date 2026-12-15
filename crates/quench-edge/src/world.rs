//! The closed world: a program no run can extend (no `eval`, no code loaded later), so the facts a solve proves of it
//! hold on every run.

use crate::proof::{Fact, Holds, sealed::Sealed};

/// The program is the whole world. Its subject is why the program is open (`ResidualProgram::dynamic_code`), or none:
/// the check reads that reason, so the proof never holds the program itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClosedWorld;

impl Sealed for ClosedWorld {}

impl Fact for ClosedWorld {
    type Subject = Option<&'static str>;
}

impl Holds for ClosedWorld {
    fn holds(&self, open_because: &Option<&'static str>) -> bool {
        open_because.is_none()
    }
}
