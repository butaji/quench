//! Plan and facts records of the compiled tiers: construct plans, online facts, the VM facts a lowering specializes to, and the length reads.

use super::*;

/// A construct plan whose receiver is its fields alone (`ConstructPlanKind::Passed`): its
/// callee, its receiver's exact shape and, per field in slot order, the field's name and where
/// its value comes from. A body that reads such a receiver's fields and lets it escape nowhere
/// keeps the values and allocates the receiver only at a leave.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScalarConstructPlan {
    pub(crate) callee: PlanCallee,
    /// The receiver's shape: its id, or for an image's plan (`PlanCallee::Image`) its
    /// `Symbol::Shape` key, which the loader interns.
    pub(crate) shape: u32,
    pub(crate) fields: smallvec::SmallVec<[(Atom, ScalarField); 4]>,
}

/// The callee a `ScalarConstructPlan` constructs by, which its code guards by identity: a closure
/// the VM made, or in an ahead image the `Symbol::HeapValue` key of the closure the closed world
/// proves the site constructs (`HeapValueRecipe::ClosureOf`), which the loader resolves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PlanCallee {
    Live(Value),
    Image(u32),
}

impl PlanCallee {
    /// The closure, where the VM made it.
    pub(crate) fn live(self) -> Option<Value> {
        match self {
            Self::Live(callee) => Some(callee),
            Self::Image(_) => None,
        }
    }
}

/// Where a field of a `ScalarConstructPlan` takes its value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ScalarField {
    /// The argument of this parameter (`undefined` past the passed ones).
    Parameter(u16),
    /// This constant, whatever is passed.
    Constant(Value),
}

impl OnlineFacts<'_> {
    /// Whether a method cache names `atom` now.
    pub(crate) fn names(&self, atom: Atom) -> bool {
        self.method_cache_atoms.contains(atom as usize)
    }
}

/// Whether `atom` of `program` names `length`, which a direct array answers from its record.
/// The program's own name decides, so code compiled for no particular VM (a static image's)
/// reads it as natively as a VM's own compile does.
pub(crate) fn names_length(program: &ResidualProgram, atom: Atom) -> bool {
    program.atoms.get(atom as usize) == Some("length")
}

/// Whether `instruction` is a plain read of `length`, which its lowering answers for any base
/// (`Lowering::array_length`), so the base needs no object record.
pub(crate) fn reads_length(program: &ResidualProgram, instruction: WideInstruction) -> bool {
    // Only a field op reads a `length`: `field_lookup` proves that of its reader.
    instruction.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::FieldLookup
        && !instruction.writes_current_this()
        && !instruction.returns_from_frame()
        && matches!(instruction.field_lookup(), Some(FieldLookup::Atom { atom, .. }) if names_length(program, atom))
}

/// The facts of the VM a lowering specializes to, fixed when the VM is built.
#[derive(Clone, Copy)]
pub(crate) struct VmFacts<'a> {
    /// Whether the host provides the IsHTMLDDA object (`CapabilityId::IsHTMLDDA`): without
    /// it, loosely only `null` and `undefined` equal `null`.
    pub(crate) html_dda: bool,
    /// Whether leaves record the guard they took (`JsStepDispatch::exit_line`).
    pub(crate) diagnostics: bool,
    /// The thresholds the compiling VM's tier controllers read: a Static fact of the code it makes.
    pub(crate) tiers: &'static Tiers,
    /// The Stable facts the code may fold under a code dependency: `None` for code that takes
    /// no dependency on this VM (`Division::Offline`).
    pub(crate) online: Option<OnlineFacts<'a>>,
    /// Whether those Stable facts come from a closed whole-program image rather than from a
    /// running VM's feedback: `Division::Frozen` instead of `Division::Online`.
    pub(crate) frozen: bool,
    /// Whole-program prototype values by atom, each guarded at its read site.
    pub(crate) frozen_fields: Option<&'a quench_runtime::dense_map::DenseMap<Value>>,
    /// The image's constant block, materialized after realm initialization.
    pub(crate) frozen_constants: Option<usize>,
    /// The scalar entry a lane body's direct calls of its own function call (`lane_region::scalar`).
    pub(crate) scalar: Option<lane_region::scalar::ScalarAbi>,
    /// The names method caches hold now, where offline code stores in place under a dependency on
    /// the atoms it stores staying unnamed (`OsrFacts::stable`): a loop region compiled for a
    /// specialized run, which a cache naming one retires (`MethodCacheAtoms::name`).
    pub(crate) held_atoms: Option<HeldAtoms<'a>>,
    /// The construct plan a construction record of a function holds now, by function and PC
    /// (`ScalarConstructPlan`): what code may keep as its field values while the object
    /// escapes nowhere (`lane_region::virtual_objects`). The code tests that the plan still
    /// holds where it would construct, so it takes no dependency on it.
    pub(crate) construct_plans: Option<&'a dyn Fn(u32, u32) -> Option<ScalarConstructPlan>>,
    /// Where an ahead lane body's leaves continue, in its base body (`lane_region::AheadLeaves`);
    /// `None` where a leave returns its exit word.
    pub(crate) ahead: Option<lane_region::AheadLeaves<'a>>,
    /// The whole-program facts of an AOT image (`compile::aot_facts`): its call targets admit the
    /// callees the unit inlines (`Lowering::closed_call`) and its Number registers are entry
    /// entry types (`int_inputs::closed_entry_types`), each a dependency on the image's invalidation word.
    pub(crate) closed: Option<&'a quench_runtime::compile::aot_facts::AotFacts>,
    /// Whether a lane body's entry is its proven entry (`lane_region::LoweredLane::proven`): its parameters' entry guards
    /// are taken as proved by the caller, so the lowering states them as held rather than testing them.
    pub(crate) proven_entry: bool,
    /// Whether the lane trusts every activation's `this` as a direct object (`Vm::this_trust`): code that
    /// holds the trust (`StableFacts::this_trust`) takes its receiver as one, and retires with the trust.
    pub(crate) this_trusted: bool,
}

/// What offline code holds of the atoms it stores (`VmFacts::held_atoms`): the names method caches
/// hold now, and the word its publication sets when a cache names one it stores
/// (`code_dependencies::Invalidation`), which a run that calls reads after each call.
#[derive(Clone, Copy)]
pub(crate) struct HeldAtoms<'a> {
    pub(crate) names: &'a quench_runtime::vm::method_cache::AtomBits,
    pub(crate) invalidation: usize,
}

impl VmFacts<'static> {
    /// The facts of no particular VM, for code shared across VMs, as a static image's is:
    /// an IsHTMLDDA object possible, no diagnostics, no known `call`, and no Stable facts.
    pub(crate) const STATIC: Self = Self {
        html_dda: true,
        diagnostics: false,
        tiers: tier_policy::STATIC_ROWS,
        online: None,
        frozen: false,
        frozen_fields: None,
        frozen_constants: None,
        scalar: None,
        held_atoms: None,
        construct_plans: None,
        ahead: None,
        closed: None,
        proven_entry: false,
        this_trusted: false,
    };
}
