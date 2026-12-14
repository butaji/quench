//! AOT as the closed-world `Projection` of the row algebra (`quench_rows`): `Tier::Aot` is the `Emit` projection of a
//! closed program, its one entry `project_program`. The program it takes names each function's control flow over
//! its rows; the facts it assumes are the closed world (`ClosedWorld`), from which the one abstract solver
//! derives every per-point fact the rows fold (`module::object`). A function, a region or a combinator alone is no
//! closed world, so `project` and `project_region` refuse.
use quench_rows::region::Region;
use quench_rows::{Combinator, Projection, Tier};
use quench_runtime::ResidualProgram;
use quench_runtime::vm::native_code::NativeTarget;

/// The fact every AOT residual assumes: the program is the whole world (no `eval`, no code loaded later), so the
/// solve's facts of it hold everywhere it runs.
pub(super) const CLOSED_WORLD: u32 = 0;

/// The facts of a closed program: the closed world itself, at every point.
pub(super) struct ClosedWorld;

impl quench_rows::projection::Facts for ClosedWorld {
    fn holds(&self, fact: u32) -> bool {
        fact == CLOSED_WORLD
    }
}

/// The AOT projection of `program`, for `target`, its entry script named `path`.
pub(super) struct Aot<'a> {
    pub(super) target: &'a NativeTarget,
    pub(super) path: String,
    pub(super) realm: super::Realm,
}

quench_stack::projection!([] Aot<'_> => Emit);

impl Projection for Aot<'_> {
    const TIER: Tier = Tier::Aot;
    type Program = ResidualProgram;
    /// The relocatable object of the closed program, which `image_link` links to an image.
    type Residual = Vec<u8>;
    /// Why the projection refuses the program: the first row or fact it could not project.
    type Refusal = String;

    fn project(&mut self, _rows: &Combinator, _facts: &impl quench_rows::projection::Facts) -> Result<Vec<u8>, String> {
        Err("a combinator alone is no closed program".into())
    }

    fn project_region(&mut self, _region: &Region, _facts: &impl quench_rows::projection::Facts) -> Result<Vec<u8>, String> {
        Err("a region alone is no closed program".into())
    }

    fn project_program(
        &mut self,
        program: &Self::Program,
        facts: &impl quench_rows::projection::Facts,
    ) -> Result<Vec<u8>, String> {
        if !facts.holds(CLOSED_WORLD) {
            return Err("an open world".into());
        }
        super::module::object(program, self.target, &self.path, (self.realm)(&self.path))
    }
}
