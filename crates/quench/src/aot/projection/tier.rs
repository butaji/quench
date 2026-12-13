//! The closed-world projection borrows the same program the solver and emitter read.
use quench_rows::projection::{Facts, ProgramRef};
use quench_rows::{Projection, Tier};
use quench_runtime::ResidualProgram;
use quench_runtime::vm::jit_backend::NativeTarget;

/// The fact every AOT residual assumes: the program is the whole world (no `eval`, no code loaded later), so the
/// solve's facts of it hold everywhere it runs.
pub(super) const CLOSED_WORLD: u32 = 0;

pub(super) fn project_closed(
    program: &ResidualProgram,
    target: &NativeTarget,
    path: &str,
) -> super::Built {
    Aot { target, path }.project(&ProgramRef(program), Facts { global: &[CLOSED_WORLD], local: &[] })
}

struct Aot<'a> {
    target: &'a NativeTarget,
    path: &'a str,
}

quench_stack::projection!([] Aot<'_> => Emit);

impl<'a> Projection for Aot<'a> {
    const TIER: Tier = Tier::Aot;
    /// The relocatable object of the closed program, which `image_link` links to an image.
    type Residual = Vec<u8>;
    /// Why the projection refuses the program: the first row or fact it could not project.
    type Refusal = String;

    type Input = ProgramRef<'a, ResidualProgram>;

    fn project(&self, program: &Self::Input, facts: Facts<'_>) -> super::Built {
        if !facts.holds(CLOSED_WORLD) {
            return Err("an open world".into());
        }
        super::module::object(program.0, self.target, self.path)
    }
}
