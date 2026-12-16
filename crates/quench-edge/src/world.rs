//! The closed world: a program no run can extend (no `eval`, no code loaded later), so the facts a solve proves of it
//! hold on every run.

use crate::proof::pure_fact;

pure_fact!(
    /// The program is the whole world. Its subject is why the program is open (`ResidualProgram::dynamic_code`), or none:
    /// the check reads that reason, so the proof never holds the program itself.
    ClosedWorld, Option<&'static str>,
    |open_because| open_because.is_none()
);
