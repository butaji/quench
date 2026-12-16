//! AOT as the closed-world `Projection` of the row algebra (`quench_rows`): `Tier::Aot` is the `Emit` projection of a
//! closed program, `Spec<&Closed, Snapshot>`. The program it takes names each function's control flow over its rows;
//! the facts it assumes are the image contract (`contract`), from which the one abstract solver derives every per-point
//! fact the rows fold (`module::object`). A function, a region or a combinator alone is no closed world, so it does not
//! type as an input.
use super::files::Closed;
use super::refusal::{ProgramRefusal, Rule};
use quench_rows::projection::Facts;
use quench_rows::residual::{Either, JonesOptimal, Residual};
use quench_rows::snapshot::{ProvenFact, Snapshot};
use quench_rows::spec::{Learn, Spec, Staged};
use quench_rows::{Projection, Tier};
use quench_runtime::vm::native_code::NativeTarget;

/// The dependency the closed world rests on: the program itself, which no run changes (an image is rebuilt from a
/// changed script, never patched).
const PROGRAM: quench_rows::Dep = quench_rows::Dep::global(quench_rows::Global::ClosedWorld);

/// The image contract, as the analysis that opens the projection: it keeps the closed program and learns the one fact
/// an edge proves of it, or refuses why a file is outside the contract.
///
/// The image contract: all an AOT residual may assume, and nothing more. An image is the program and the support
/// object (`replay_support`) alone, so it assumes that
/// - the program is the whole world: it constructs no code at run time (`eval`, `new Function`, `with`; the engine
///   image runs those, behind `--engine-for-dynamic-code`), so every fact the closed solve proves of it holds on
///   every run (`ProvenFact::ClosedWorld`);
/// - values cross to the support object in the one value encoding (`staged::value_encoding::ValueLayout`), which
///   both include from one file;
/// - the target is the one it is projected for (`NativeTarget`).
///
/// Everything else is a run-time input the residual reads at an edge and never folds: the arguments, the
/// environment, standard input and the clock. The contract is the one fact an edge proves of the program; the
/// projection takes no other.
pub(super) struct Contract;

impl<'c> Learn<&'c Closed, ()> for Contract {
    type Facts = Snapshot;
    type Refusal = Rule;

    fn learn(&mut self, closed: &&'c Closed, _: ()) -> Result<Snapshot, Rule> {
        use quench_rows::snapshot::Proof;
        use quench_rows::{Generation, Stamp};
        let stamp = Stamp { dependency: PROGRAM, generation: Generation::INITIAL };
        let open_because = closed.files().iter().find_map(|file| file.program().dynamic_code());
        let proven = quench_edge::prove_closed_world(open_because)
            .ok_or_else(|| Rule::DynamicCode(open_because.unwrap_or_default().to_owned()))?;
        Ok(Snapshot::single(Proof::new(&proven, stamp)))
    }
}

/// A projection's plan: the relocatable object of a closed program, which nothing runs. Only the lifecycle's
/// `specialize` makes one, and only installing it (`image_link::link_object`) makes an executable.
pub(in crate::aot) type Plan = quench_rows::lifecycle::Plan<quench_rows::depth_state::Closed, JonesOptimal<Object>>;

/// The relocatable object of a closed program, which nothing runs before `image_link::link_object` links it.
#[derive(Debug)]
pub(in crate::aot) struct Object(Vec<u8>);

impl AsRef<[u8]> for Object {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// Project a closed program for this native target.
pub(super) struct Aot<'a> {
    pub(super) target: &'a NativeTarget,
}

quench_stack::projection!([] Aot<'_> => Emit);

impl<'c> Spec<&'c Closed, Snapshot> for Aot<'_> {
    /// The relocatable object of the closed program, certified Jones-optimal before `image_link` links it.
    type Code = JonesOptimal<Object>;
    type Facts = Snapshot;
    /// Why the projection refuses the program: a whole-program rule, or the functions whose rows refuse.
    type Refusal = ProgramRefusal;

    fn spec(&mut self, input: Staged<&'c Closed, Snapshot>) -> Result<Staged<Self::Code, Snapshot>, ProgramRefusal> {
        if !input.facts.holds(ProvenFact::ClosedWorld) {
            return Err(ProgramRefusal::Program(Rule::OpenWorld));
        }
        let object = super::module::object(input.code, self.target)?;
        // An image keeps no exit edge: the closed solve refuses every open guard (`Missing::OpenGuard`), so no guard
        // leaves the code, and its support edges are calls that name no exit (`residual_report::census`).
        match Residual::classify(Object(object), Vec::new()) {
            Either::Left(residual) => Ok(Staged::new(residual, input.facts)),
            Either::Right(residual) => {
                Err(ProgramRefusal::Program(Rule::GuardExits { guards: residual.certificate().exits as u64 }))
            }
        }
    }
}

impl Projection<&Closed> for Aot<'_> {
    const TIER: Tier = Tier::Aot;
}
