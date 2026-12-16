//! The one admission policy for compiles: every question that decides whether a callee or a
//! body compiles, and every reason it does not, lives here. A refused compile records its
//! `Refusal` (`compiled::refusal`), named by its `Display`.

use super::lane_unit::CalleeBinding;
use crate::compiled::Refusal;
use quench_runtime::bytecode::{Function, ResidualProgram};
use quench_runtime::vm::Vm;

/// A snapshot of the process decision, captured once at the lane entry.
#[derive(Clone, Copy)]
pub struct BodyPolicy(bool);

/// The kinds of unit the specializer decides.
#[derive(Clone, Copy)]
pub enum UnitKind {
    /// A function's lane body: u-jit under the Cranelift tiers, or b-jit stencils under `--b-jit`.
    Body(BodyPolicy),
    /// A loop region, under its memory policy's loop tier.
    Region(quench_runtime::MemoryPolicy),
    /// An ahead image's body, lowered at build time or installed at run time: the one AOT kind. No JIT
    /// mode or memory policy gates it.
    Ahead,
    /// A b-jit (stencil) body: its facts decide it (`specialize`).
    Base,
    /// A Wasm function's specialization (its lowered body and entry): always cleared.
    Wasm,
    /// A Wasm module compiled whole at its first entry, when the runtime's first-entry flag allows it.
    WasmEager,
    /// A hot regexp program's native search (`regexp_native::start`): always cleared, since only a VM
    /// under a compiling mode counts its searches toward one (`regexp_native::enable`).
    Regexp,
    /// A Wasm program's module compile at a root (`Vm::wasm_module_unit`): the program is Wasm, and a
    /// root-only compile names its root.
    WasmModule,
    /// A JavaScript function claimed by a tier at an entry: the Cranelift tiers, or lane bodies on the
    /// stencil tier, for a function that is not Wasm.
    Claim,
}

/// Evidence for paying a body's entry cost at this decision point.
/// Recompute after specialization and again when publishing, since both
/// the residual work and the set of native callers can change.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum EntryDemand {
    #[default]
    Short,
    LocalWork,
    NativeCaller,
}

/// A residual cleared for placement. Keep its local profitability independent
/// of transient caller demand, since publication checks demand again.
pub struct PaidEntry(bool);

impl PaidEntry {
    pub fn for_residual(native_caller: bool, local_work: bool) -> Option<Self> {
        EntryDemand::of(native_caller, || local_work).pays().then_some(Self(local_work))
    }

    pub fn amortizes_locally(self) -> bool {
        self.0
    }
}

impl EntryDemand {
    /// A native caller needs the entry even for a short residual. In that
    /// case there is no need to scan the code or lease the published body.
    pub fn of(native_caller: bool, amortizes: impl FnOnce() -> bool) -> Self {
        if native_caller {
            Self::NativeCaller
        } else if amortizes() {
            Self::LocalWork
        } else {
            Self::Short
        }
    }

    pub const fn pays(self) -> bool {
        !matches!(self, Self::Short)
    }
}

/// What the gate's decisions read of the unit, computed by the entry that asks, and carried by the
/// request so proven facts can flow through the same path.
#[derive(Clone, Copy, Default)]
pub struct UnitFacts {
    /// The body's rows cover the stencil tier (`base_region::covers`).
    pub covers: bool,
    pub entry: EntryDemand,
    /// The body indexes a parameter that is a typed array (`indexes_typed_parameter`).
    pub indexes_typed: bool,
    /// The runtime compiles Wasm modules whole at their first entry (`wasm_modules_compile_at_first_entry`).
    pub wasm_first_entry: bool,
    /// The program is a Wasm program (`ProgramKind::Wasm`), for `UnitKind::WasmModule`.
    pub wasm_program: bool,
    /// A root-only compile names its root (`WasmModule`).
    pub root_ok: bool,
    /// A lane body may run on the stencil tier here: lane methods are enabled and b-jit runs (`UnitKind::Claim`).
    pub base_lane_allowed: bool,
}

impl UnitKind {
    /// The imperative edge. The request that crosses it contains only data.
    pub fn body() -> Self {
        Self::Body(BodyPolicy(tier_runs(&[Tier::Base])))
    }
}

/// The unit of an ahead image's body.
pub fn ahead_unit() -> Option<CompiledUnit> {
    specialize(UnitRequest {
        kind: UnitKind::Ahead,
        facts: UnitFacts::default(),
    })
    .compiled()
}

/// One request to specialize a unit (`specialize`): what it is and the facts its decisions read.
#[derive(Clone, Copy)]
pub struct UnitRequest {
    pub kind: UnitKind,
    pub facts: UnitFacts,
}

/// The outcome of `specialize`: a unit cleared to compile, a body too short to amortize its
/// entry (`Short`, refused as `NotAmortized`), or declined by the mode, the policy or its facts.
pub enum Decision<T> {
    Compile(T),
    Short,
    Declined,
}

impl<T> Decision<T> {
    /// The unit, where the decision cleared it.
    pub fn compiled(self) -> Option<T> {
        match self {
            Self::Compile(unit) => Some(unit),
            _ => None,
        }
    }
}

/// A unit cleared to compile. Its fields are private to this module, so `specialize` is the
/// only way to obtain one; copies of it are the same proof.
#[derive(Clone, Copy)]
pub struct CompiledUnit {
    /// The most machine code the unit may compile to (`code_ceiling`).
    ceiling: usize,
}

impl CompiledUnit {
    /// The most machine code the unit may compile to: the specializer's one code-size policy,
    /// by the kind of unit, for every language's compile (`compile_function`'s budget).
    pub fn code_ceiling(self) -> usize {
        self.ceiling
    }
}

/// The code-size policy of a unit of `kind`: a regexp program's search, or a lane body or region
/// (every other kind).
const fn code_ceiling(kind: UnitKind) -> usize {
    use quench_runtime::vm::tier_policy::{
        AHEAD_BODY_MAX_CODE_BYTES, LANE_BODY_MAX_CODE_BYTES, REGEXP_NATIVE_MAX_CODE_BYTES,
    };
    match kind {
        UnitKind::Regexp => REGEXP_NATIVE_MAX_CODE_BYTES,
        // An image body compiles once, offline: the JIT lane body's warm-up bound is not its cost.
        UnitKind::Ahead => AHEAD_BODY_MAX_CODE_BYTES,
        _ => LANE_BODY_MAX_CODE_BYTES,
    }
}

/// Base stencils distinguish an uncovered body from one whose entry cost is too high.
const fn base_decision(facts: UnitFacts) -> Decision<CompiledUnit> {
    if !facts.covers {
        return Decision::Declined;
    }
    if !facts.entry.pays() {
        return Decision::Short;
    }
    decide(UnitKind::Base, !facts.indexes_typed)
}

const fn decide(kind: UnitKind, cleared: bool) -> Decision<CompiledUnit> {
    if cleared {
        Decision::Compile(CompiledUnit { ceiling: code_ceiling(kind) })
    } else {
        Decision::Declined
    }
}

/// The one specializer for every language and tier. Const evaluation forbids consulting the
/// running process, mutating the VM or installing code while deciding the request.
pub const fn specialize(request: UnitRequest) -> Decision<CompiledUnit> {
    let UnitRequest { kind, facts } = request;
    let cleared = match kind {
        UnitKind::Base => return base_decision(facts),
        UnitKind::WasmEager => facts.wasm_first_entry,
        UnitKind::Claim => facts.base_lane_allowed && !facts.wasm_program,
        UnitKind::WasmModule => facts.wasm_program && facts.root_ok,
        UnitKind::Body(BodyPolicy(allowed)) => allowed,
        UnitKind::Region(policy) => quench_runtime::vm::tier_policy::by_policy(policy).loop_tier,
        UnitKind::Ahead | UnitKind::Wasm | UnitKind::Regexp => true,
    };
    decide(kind, cleared)
}

/// The tiers of the JIT mode, as the specializer names them.
pub use quench_runtime::jit_mode::Tier;

/// Whether the process's JIT mode lets `tiers` run: the specializer's one reading of the mode,
/// which every other tier decision of the engine takes from here.
#[inline]
pub fn tier_runs(tiers: &[Tier]) -> bool {
    quench_runtime::jit_mode::tiers_allowed(tiers)
}

/// How a function's interpreter records specialize (`dispatch_fast::derive_lane_view`): the
/// interpreter's own projection of the function, decided here as every compiled unit is.
#[derive(Clone, Copy)]
pub struct RecordPlan {
    /// The int32 kinds may speculate: the interpreter retires a speculation whose `IncDec`
    /// overflows, and the lane retires them once native code, whose updates retire nothing,
    /// hands it an activation (`retire_after_native`).
    pub speculates: bool,
    /// Only a VM that permits online compilation can install native loop entries.
    pub loops: LoopPlacement,
}

#[derive(Clone, Copy)]
pub enum LoopPlacement {
    Rows,
    NativeSites,
}

/// Capture mode and program kind before the lane is derived. Fusion and loop
/// installation must agree on whether to reserve a standalone back edge.
pub fn record_plan(vm: &Vm, kind: quench_runtime::bytecode::ProgramKind) -> RecordPlan {
    use super::CompiledJsTierInline;
    let loops = if vm.tier_may_run(Tier::ANY) && kind != quench_runtime::bytecode::ProgramKind::Wasm {
        LoopPlacement::NativeSites
    } else {
        LoopPlacement::Rows
    };
    RecordPlan {
        loops,
        speculates: crate::compiled::lane_words::speculation_allowed(),
    }
}

/// Retires the speculative int32 kinds (`RecordPlan::speculates`) after native code handed the lane what it may have
/// stepped as doubles (`handed`: frames it left, or an activation it ran on with a speculative register no longer an
/// int32, `int_steps::native_handed_doubles`): a native tier steps a register as a double without the interpreter's
/// retirement (a widened stencil row, a Cranelift float increment), so the records reading it take their checked forms first.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn retire_after_native(vm: &quench_runtime::vm::Vm, handed: impl FnOnce() -> bool) {
    if crate::compiled::lane_words::speculation_allowed() && handed() {
        vm.retire_int_speculation();
    }
}

/// Whether `callee` may run inlined into a lane unit under the call's `binding`. A callee bound
/// by identity is admitted by its call's guard; a function-bound one must be a plain activation
/// the compiled tier takes.
pub fn admit_callee(
    program: &ResidualProgram,
    callee: &Function,
    binding: CalleeBinding,
) -> Result<(), Refusal> {
    let admitted = binding != CalleeBinding::Function
        || (callee.plain_activation(program) && crate::js_compiled::eligible(callee, program));
    if admitted {
        Ok(())
    } else {
        Err(Refusal::CalleeNotEligible)
    }
}

/// Whether the process runs `--b-jit`, where a Wasm module is stitched from stencils, not compiled
/// whole by the Wasm tier's Cranelift specializer.
#[inline]
pub fn wasm_stencils_only() -> bool {
    let cap = quench_runtime::jit_mode::process();
    cap.allows(quench_rows::Depth::Stencil) && !cap.allows(quench_rows::Depth::Full)
}
