//! Plain data the lane and the compiled tiers both speak: the lane stack's words, a body's locals, an operand
//! site's class and the capture-stores tag. Owned below both (the compiled tiers' crate), so neither reaches
//! into the other for them.
use quench_runtime::Value;

/// The words of a lane run's direct calls that change per entry (`Vm::stack_entry_in_lane`): the end of
/// the frames the run may nest above the activations' top, and the end of the values' capacity, which
/// a reallocation of the values moves (`LaneStack::reserve_values`) during a run.
#[derive(Clone, Copy)]
pub(crate) struct LaneStackEntry {
    pub(crate) frames_end: usize,
    pub(crate) values_end: usize,
}

/// The addresses a lane run's direct calls push through (`Vm::stack_storage_in_lane`), bound once per run
/// (`BodyRunContext::bind_run`). Each names a field of the `LaneStack` the `Vm` owns, or a table mapped
/// once for the stack, so none moves while the run's `LaneStack` stands: a reallocation changes the
/// values' or the records' buffer, never their top words.
#[derive(Clone, Copy)]
pub(crate) struct LaneStackStorage {
    pub(crate) values_top: usize,
    pub(crate) activations_top: usize,
    /// The plain frames' words (`PlainFrames`), and the cells of the native header bound, the frames
    /// below the plain headers, and the body top (`LaneStack::plain_depth_limit` and the rest). Their
    /// values change per entry; these addresses do not.
    pub(crate) plain_depth: usize,
    pub(crate) plain_depth_limit: usize,
    pub(crate) activation_count: usize,
    pub(crate) body_table: usize,
    pub(crate) body_top: usize,
    pub(crate) native_table: usize,
}

/// The words a lane run's direct calls push onto, bound together (`Vm::stack_words_in_lane`).
#[derive(Clone, Copy)]
pub(crate) struct LaneStackWords {
    pub(crate) entry: LaneStackEntry,
    pub(crate) storage: LaneStackStorage,
}

/// What a body entered on a lane context reads of its function's locals.
#[derive(Clone, Copy)]
pub(crate) struct BodyLocals {
    /// The locals' address and count (`JsStepDispatch::native_locals`).
    pub(crate) locals: *mut Value,
    pub(crate) count: usize,
    /// The word of the storage the environment-owned ones live in (`JsStepDispatch::environment_storage`).
    pub(crate) environment: u64,
}

/// Which caller's rows `body_locals` resolves the locals for. The two callers answer alike for an activation with
/// a window and for a frame whose storage covers its function; they differ in the shapes named on each variant. The
/// difference is kept here, as each caller's rows were compiled against it, rather than merged unchecked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LocalsOf {
    /// A lane body's rows (`Vm::bind_body_entry`). The top activation's window where its function has a window layout
    /// and the context's environment is made (`activation_window`); else the VM frame's storage, counted by its length,
    /// with no environment storage. A pending run (`CALLEE_ACTIVATION_PENDING`, whose activation is not pushed yet) is
    /// resolved the same way, from the activations pushed so far, as it always was. The OSR answer for such a run is
    /// nothing, which differs; no OSR caller binds a pending run, so the two never meet.
    Body,
    /// An OSR loop region's rows (`osr_lane::bind_frame`). The top activation's window where it is an environment
    /// activation (`script.environment`), made or not; nothing where the top activation is not one. Without an
    /// activation, the VM frame's own storage where it covers the function, else, where the function addresses a
    /// local, the window past the register file the run binds, and nothing where it addresses none. A loop region
    /// has no environment rows, so it takes no environment storage.
    Osr,
}

/// The kinds of a site's operands ordered by how much a specialization must allow: a site never
/// declined (`Unseen`), only int32s, Numbers whose int32 step failed, anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum OperandClass {
    Unseen,
    Int32,
    Number,
    Any,
}

/// The tag of a `LaneContext::capture` whose every dense slot a store may write directly:
/// its environment admits every direct store (`Vm::admits_every_direct_store`) and is in the
/// remembered set already, so a write needs no barrier until the next collection, which
/// retires the target that tagged it.
pub(crate) const CAPTURE_STORES: usize = 1;

/// Restore the semantic header at the event that replaces its native owner.
/// `LoopSite::header_row` of a retired site (`loop_retire_in_lane`): no record, so the site
/// never holds its header again.
pub(crate) const RETIRED_HEADER: quench_runtime::vm::engine_types::LaneRow =
    quench_runtime::vm::engine_types::LaneRow::new(std::ptr::null(), quench_runtime::vm::engine_types::RowKind::of("retired_header", &[]));
