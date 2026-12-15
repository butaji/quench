//! AOT as the closed-world `Projection` of the row algebra (`quench_rows`): `Tier::Aot` is the `Emit` projection of a
//! closed program, its one entry `project_program`. The program it takes names each function's control flow over
//! its rows; the facts it assumes are the image contract (`contract`), from which the one abstract solver
//! derives every per-point fact the rows fold (`module::object`). A function, a region or a combinator alone is no
//! closed world, so `project` and `project_region` refuse.
use quench_rows::region::Region;
use super::refusal::{ProgramRefusal, Rule};
use quench_rows::{Combinator, Exits, JonesOptimal, Projection, ResidualExits, Tier, certify};
use quench_runtime::ResidualProgram;
use quench_runtime::vm::native_code::NativeTarget;

/// The fact every AOT residual assumes: the program is the whole world (no `eval`, no code loaded later), so the
/// solve's facts of it hold everywhere it runs.
pub(super) const CLOSED_WORLD: u32 = 0;

/// The image contract: all an AOT residual may assume, and nothing more. An image is the program and the support
/// object (`replay_support`) alone, so it assumes that
/// - the program is the whole world: it constructs no code at run time (`eval`, `new Function`, `with`; the engine
///   image runs those, behind `--engine-for-dynamic-code`), so every fact the closed solve proves of it holds on
///   every run (`CLOSED_WORLD`);
/// - values cross to the support object in the one value encoding (`staged::value_encoding::ValueLayout`), which
///   both include from one file;
/// - the target is the one it is projected for (`NativeTarget`).
///
/// Everything else is a run-time input the residual reads at an edge and never folds: the arguments, the
/// environment, standard input and the clock. The contract is the one fact an edge proves of the program
/// (`contract`); the projection takes no other.
#[derive(Clone, Copy)]
struct ClosedWorld;

/// The subject is why the program is open (`ResidualProgram::dynamic_code`), or none: the edge checks that reason,
/// so the proof never holds the program itself.
impl quench_rows::Fact for ClosedWorld {
    type Subject = Option<&'static str>;
    fn holds(self, open_because: &Option<&'static str>) -> bool {
        open_because.is_none()
    }
}

/// The dependency the closed world rests on: the program itself, which no run changes (an image is rebuilt from a
/// changed script, never patched).
const PROGRAM: quench_rows::Dep = quench_rows::Dep::global(quench_rows::Global::ClosedWorld);

/// The snapshot an image is specialized against: the closed world, proven of `program` at the edge, or why the
/// program is outside the contract.
pub(super) fn contract(program: &ResidualProgram) -> Result<quench_rows::snapshot::Snapshot, Rule> {
    use quench_rows::snapshot::{Proof, Snapshot};
    use quench_edge::Edge;
    use quench_rows::binding::EdgeMint;
    use quench_rows::{Generation, Stamp};
    let stamp = Stamp { dependency: PROGRAM, generation: Generation::INITIAL };
    let open_because = program.dynamic_code();
    match Edge.prove(ClosedWorld, open_because) {
        Some(proven) => {
            let proof = Proof::new(CLOSED_WORLD, proven, stamp);
            Ok(Snapshot::new(Vec::new(), Vec::new(), Vec::new(), vec![proof]))
        }
        None => Err(Rule::DynamicCode(open_because.unwrap_or_default().to_string())),
    }
}

/// A projection's plan: the relocatable object of a closed program, which nothing runs. Only the lifecycle's
/// `specialize` makes one, and only installing it (`image_link::link_object`) makes an executable.
pub(in crate::aot) type Plan = quench_rows::lifecycle::Plan<quench_rows::lifecycle::Pending, JonesOptimal<Object>>;

/// The relocatable object of a closed program, which nothing runs before `image_link::link_object` links it.
#[derive(Debug)]
pub(in crate::aot) struct Object(Vec<u8>);

impl AsRef<[u8]> for Object {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// An image keeps no exit edge: the closed solve refuses every open guard (`Missing::OpenGuard`), so no guard leaves
/// the code, and its support edges are calls that name no exit (`residual_report::census`).
impl ResidualExits for Object {
    fn exits(&self) -> Exits {
        Exits::default()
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
    /// The relocatable object of the closed program, certified Jones-optimal before `image_link` links it.
    type Residual = JonesOptimal<Object>;
    /// Why the projection refuses the program: a whole-program rule, or the functions whose rows refuse.
    type Refusal = ProgramRefusal;

    fn project(&mut self, _rows: &Combinator, _facts: &impl quench_rows::projection::Facts) -> Result<Self::Residual, ProgramRefusal> {
        Err(ProgramRefusal::Program(Rule::CombinatorAlone))
    }

    fn project_region(&mut self, _region: &Region, _facts: &impl quench_rows::projection::Facts) -> Result<Self::Residual, ProgramRefusal> {
        Err(ProgramRefusal::Program(Rule::RegionAlone))
    }

    fn project_program(
        &mut self,
        program: &Self::Program,
        facts: &impl quench_rows::projection::Facts,
    ) -> Result<Self::Residual, ProgramRefusal> {
        if !facts.holds(CLOSED_WORLD) {
            return Err(ProgramRefusal::Program(Rule::OpenWorld));
        }
        let object = super::module::object(program, self.target, &self.path, (self.realm)(&self.path))?;
        certify(Object(object))
            .map_err(|exits| ProgramRefusal::Program(Rule::GuardExits { guards: exits.guards as u64 }))
    }
}
