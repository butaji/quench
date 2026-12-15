//! Region analysis: why a loop region was declined, the facts it proved and its vector rows.

use super::*;

/// Why a backward jump was excluded from OSR before native code generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionRejection {
    RegionTooLarge,
    UnsupportedInstruction(u16),
    RegisterLimit,
    CaptureLimit,
    ArrayLimit,
    FieldLimit,
    FieldStoreLimit,
    FieldMutation,
    /// An array the region indexes is a register it defines other than by reading an
    /// element or field or moving one (`LoopRegion::dynamic_arrays`), as a capture's value.
    ArrayRedefined,
}

/// The executable residual of a function's staged rows. A row retains its original PC
/// when quickened, so the interpreter and native tiers share the same sites and exits.
/// The header holds the entry's read plan and the optional operand facts precede it.
pub struct SpecializedRegion {
    pub(super) cells: Box<[std::cell::UnsafeCell<LaneInstruction>]>,
    /// The records of `cells` before the first record, which hold the header and feedback bytes.
    pub(super) front: usize,
    /// The first record, kept so each activation's entry reads it with one load (`base`).
    pub(super) first: Ip,
    pub(super) feedback: bool,
    /// Per record, the kind of the row it runs (`LaneRow`), written with its handler.
    pub(super) kinds: Box<[std::cell::Cell<RowKind>]>,
}

/// A run of records one record executes (`vector_region_row`).
pub struct VectorRegion {
    /// The run's first record.
    pub first: usize,
    pub steps: Box<[Step]>,
    /// The staged operations the run's `Step::Row`s run.
    pub rows: Box<[Row]>,
    pub spills: Box<[u16]>,
    /// The records the run covers; the record after them continues.
    pub records: usize,
    pub end: Leave,
    /// The register the record after the run reads as its carried accumulator, which its
    /// producer, the run's last record, wrote; `NO_ACCUMULATOR` for none.
    pub acc: u16,
    /// The i32 comparison jump after the run when it closes a loop the run begins: the run
    /// then takes the back edge itself, its bank kept across iterations.
    pub looping: Option<RegionLoop>,
}

/// A b-jit body's row entries in its code, as the cell publishes them: its row entry (`rows`), its proven-arguments
/// row entry (`proven`, past the Number guards `numbers` names) and whether it reads `this` from its context header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowEntries {
    pub rows: usize,
    pub proven: usize,
    pub numbers: u64,
    pub uses_this: bool,
}

/// The Stable facts a region's code folded (`typed_ir::BindingTime::Stable`), each the subject
/// of a code dependency its publication takes (`ProgramStore::publish_lane_method`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StableFacts {
    /// Exact shapes of prototypes whose values it holds (`heap::record_prototype_values`).
    pub holders: Box<[u32]>,
    /// The chains it read those values through, whose prototypes' layouts it holds
    /// (`Heap::record_prototype_chain`).
    pub chains: Box<[crate::code_dependencies::PrototypeChain]>,
    /// Global cells whose values it holds (`heap::record_global_value`).
    pub globals: Box<[crate::heap::GlobalFact]>,
    /// The heap identities its code names (`Lowering::is_identity`), which its publication keeps alive.
    pub roots: crate::folded_roots::FoldedRoots,
    /// Global objects whose layout it holds (`heap::record_global_layout`).
    pub layouts: Box<[crate::heap::GlobalLayoutFact]>,
    /// Global slots it stores to, or reads the `typeof` of, by the slot's observed type
    /// (`Heap::record_slot_observation`).
    pub slots: Box<[crate::code_dependencies::SlotDependency]>,
    /// Constructors whose `prototype` it holds for an `instanceof` (`Vm::instanceof_fact`).
    pub instanceofs: Box<[crate::code_dependencies::InstanceofFact]>,
    /// Exact shapes of objects whose layout it holds past a call (`Vm::shape_is_stable`): the
    /// first object to leave one retires it (`Heap::record_shape`).
    pub shapes: Box<[u32]>,
    /// The program whose root constant the code folds (`Lowering::root_constant_read`): its
    /// publication subscribes the program's second root run (`ProgramStore::record_root_constants`).
    pub root_program: Option<crate::vm::program_store::ProgramId>,
    /// Whether it holds the typed views it proved past a call (`staged::HeldViews`): the first
    /// change of a live view retires it (`heap::record_typed_views`).
    pub views: bool,
    /// Whether it takes every activation's `this` as a direct object under the lane's `this` trust
    /// (`Vm::this_trust`): retiring the trust retires it (`heap::record_this_trust`).
    pub this_trust: bool,
    /// The feedback owners of the PCs whose operand feedback it read (`Vm::region_operand_specializations`): a site
    /// gaining a bit retires it (`code_dependencies::site_feedback_stamp`).
    pub sites: Box<[u32]>,
    /// Whether its fast array appends hold the array-integrity fact: a break of it retires the code
    /// (`code_dependencies::integrity_stamp`).
    pub integrity: bool,
    /// The argument observations of the call sites its plans read (`Specializations::observed_calls`): a widened
    /// observation retires it (`code_dependencies::subscribe_argument_observation`).
    pub arguments: Box<[quench_rows::Dep]>,
}

/// A loop analysis failure attributed to the function PC whose requirement blocked it.
/// Limits that apply to the whole region point at its backedge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionAnalysisFailure {
    pub reason: RegionRejection,
    pub pc: u32,
}

/// Storage and guest-call allowance proved before an inlined body runs.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct LaneRecoverySpace {
    pub values: usize,
    pub activations: usize,
}

/// What a published lane body's activation returns natively, so a direct caller types the call's
/// result with it (`call_results`): the join of the types its own activation returns, from the facts
/// at each return. A value a leave returns to the caller is not in the result: the caller guards the
/// result at its completion.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeSummary {
    pub result: Type,
}

#[derive(Clone, Copy, Default)]
pub struct Bucket {
    pub key: u64,
    pub first: u32,
    pub count: u16,
}

#[derive(Clone, Copy)]
pub struct Case {
    pub index: u16,
    pub record: u32,
}

/// A unit's leaves, each place once, ordered by leave word, over its interned sigs. Built once per compile and
/// kept by the body it publishes; its tables hold no spare capacity.
#[derive(Default)]
pub struct ExitTable {
    pub sigs: Vec<ExitSig>,
    pub sites: Vec<ExitSite>,
}

/// Why a loop site's compiled region was not entered at its header on one attempt. Each decline is
/// counted on its site (`LoopSite::declines`) and reported under `QUENCH_TRACE=js-jit`, the first of
/// each reason as a trace line. An entry-contract decline also feeds back as a leave at the header, so
/// the next compile widens the contract that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionDecline {
    /// The region's code is still awaited: its compile is under way and its poll waits (`LoopTier::awaits_code`).
    Awaiting,
    /// This attempt started the region's compile, so the interpreter runs the header meanwhile.
    Compiling,
    /// An inlined callee's capture has no environment or no value (`loop_entry_checked_in_lane`).
    CalleeCapture,
    /// A capture the region reads has no initialized value at entry.
    Capture,
    /// A field the region reads has no cached value for its receiver, or is a private name.
    Field,
    /// A dynamic field's entry value is not a Number its representation holds.
    FieldNumber,
    /// The entry record has no room left for a field value.
    EntryFull,
    /// The arrays do not match the region: a non-dense or prototype-indexed written array, a
    /// typed array through a field, mixed views, or no record (`loop_tier::lane_loop_arrays`).
    Array,
    /// A field store's slot address is not admitted.
    FieldStore,
    /// An inlined call's callee is not activated in place now.
    Inlined,
    /// The entry's element views differ from the compiled code's, and no compilation remains (`LoopTier::select`).
    Views,
    /// The site may not compile here: its compilations ran out, or the memory policy compiles no loop regions (`LoopTier::may_run`).
    NoCompile,
    /// The region needs a VM frame the frameless lane lacks (`CompiledOsrRegion::needs_frame`).
    Frame,
    /// The lane has no room for the activations the region's calls would make; it grows for the next entry.
    Room,
    /// The activation keeps its locals in the window past its registers (`lane_context_locals_in_window`).
    Locals,
    /// The code left at its header before any iteration: an entry contract, the entry bounds, the
    /// call budget or the fault guard failed. Fed back as a leave at the header.
    EntryContract,
    /// The region's entry cell held its stub, so its code did not run.
    Stub,
}

impl RegionDecline {
    /// Every decline, in the order the report lists them.
    pub const ALL: [Self; 17] = [
        Self::Awaiting,
        Self::Compiling,
        Self::CalleeCapture,
        Self::Capture,
        Self::Field,
        Self::FieldNumber,
        Self::EntryFull,
        Self::Array,
        Self::FieldStore,
        Self::Inlined,
        Self::Views,
        Self::NoCompile,
        Self::Frame,
        Self::Room,
        Self::Locals,
        Self::EntryContract,
        Self::Stub,
    ];
    /// The number of declines.
    pub const COUNT: usize = Self::ALL.len();

    pub fn index(self) -> usize {
        self as usize
    }

    /// The name the report and the trace give this decline.
    pub fn name(self) -> &'static str {
        if let Some(name) = self.early_name() {
            return name;
        }
        match self {
            Self::Inlined => "inlined",
            Self::Views => "views",
            Self::NoCompile => "no-compile",
            Self::Frame => "frame",
            Self::Room => "room",
            Self::Locals => "locals",
            Self::EntryContract => "entry-contract",
            Self::Stub => "stub",
            Self::Awaiting
            | Self::Compiling
            | Self::CalleeCapture
            | Self::Capture
            | Self::Field
            | Self::FieldNumber
            | Self::EntryFull
            | Self::Array
            | Self::FieldStore => unreachable!("`early_name` names every other decline"),
        }
    }

    /// The names of the declines `name` matches first, `None` for the rest.
    fn early_name(self) -> Option<&'static str> {
        Some(match self {
            Self::Awaiting => "awaiting",
            Self::Compiling => "compiling",
            Self::CalleeCapture => "callee-capture",
            Self::Capture => "capture",
            Self::Field => "field",
            Self::FieldNumber => "field-number",
            Self::EntryFull => "entry-full",
            Self::Array => "array",
            Self::FieldStore => "field-store",
            Self::Inlined
            | Self::Views
            | Self::NoCompile
            | Self::Frame
            | Self::Room
            | Self::Locals
            | Self::EntryContract
            | Self::Stub => return None,
        })
    }
}

impl RegionAnalysisFailure {
    /// The region stops only at a call, which may run inlined once the site is hot.
    #[inline]
    pub fn is_call_boundary(self) -> bool {
        matches!(self.reason, RegionRejection::UnsupportedInstruction(opcode) if is_call_rejection(opcode))
    }
}

impl SpecializedRegion {
    /// The first record.
    #[inline]
    pub fn base(&self) -> Ip {
        self.first
    }
}

impl std::ops::Deref for SpecializedRegion {
    type Target = [std::cell::UnsafeCell<LaneInstruction>];

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.cells[self.front..]
    }
}
