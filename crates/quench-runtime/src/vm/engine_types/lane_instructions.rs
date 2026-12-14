//! Lane instructions: the decoded record, its operands, completions and exits.

use super::*;

pub struct StringCaseFilter {
    /// The first of the selector's program constants. The record's operand holds the filter in
    /// place of the immediate, so the filter is the authority for its constant run.
    pub start: u32,
    pub short_lengths: u64,
    pub max_length: usize,
    pub buckets: Box<[Bucket]>,
    pub cases: Box<[Case]>,
}

/// What a suspended frame's windowed resumes derive from its function and environment alone,
/// kept on its record (`FrameRecord::window_plan`) while its key holds (`PlanKey`). Each resume
/// of a generator or async body re-derived them. The key and the locals lie flat, their flags
/// together: as a tuple and an option they took each record 88 bytes, flat 72.
#[derive(Clone, Copy)]
pub struct WindowPlan {
    pub collection_epoch: u64,
    pub context_epoch: u64,
    pub key_env: Value,
    pub view: *const LaneView,
    pub parent: Value,
    pub capture: *const usize,
    /// The window's locals (`locals`): their captured-slot mask and own slot storage.
    pub locals_captured: u64,
    pub own_slots: *const crate::heap::EnvironmentSlots,
    pub key_captured: bool,
    pub has_locals: bool,
    pub has_own_slots: bool,
    /// Whether the window carries an environment after the registers (`Vm::window_layout`).
    pub environment: bool,
}

/// The plain headers a record was pushed over (`LaneStack::seal_plain`): the `PlainFrames` words
/// as they stood, which come back when the records count `records` again (`unseal_plain`).
#[derive(Clone, Copy)]
pub struct PlainSegment {
    /// The records below the headers: they lie between record `records - 1` and record `records`.
    pub records: usize,
    pub depth: usize,
    pub registers: *mut Value,
    pub program: ProgramId,
}

/// A function's register window as a lane activation starts it: its initial value in the first
/// `fill` registers, then the parameters at their base.
#[derive(Clone, Copy)]
pub struct ActivationShape {
    pub registers: u16,
    /// The locals the window holds right after its registers, initialized `undefined`
    /// (as a frame's are), which a local access reads and writes there.
    pub locals: u16,
    pub parameters: u16,
    pub params: u16,
    pub initial: Value,
    /// The registers initialized: the prefix an entry may read before writing
    /// (`RegisterRoots::entry_fill`), or all of them where a collection scans the window whole.
    pub fill: u16,
}

impl ActivationShape {
    /// The window words a frame of this shape holds: its registers, then its locals.
    #[inline(always)]
    pub fn window_words(self) -> usize {
        usize::from(self.registers) + usize::from(self.locals)
    }
}

/// What a JavaScript activation's return yields to its call: one byte, so a plain return
/// tests it once.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Completion {
    /// The returned value.
    Plain,
    /// The returned value, from an activation of another program than its caller's, whose
    /// return makes the caller's program the lane's again (`enter_program_in_lane`).
    Cross,
    /// A `new` made it: `this` unless it returns an object.
    Constructs,
    /// A `new` of another program's constructor: `Constructs`, whose return makes the
    /// caller's program the lane's again as `Cross` does.
    CrossConstructs,
    /// It runs the method a forwarding constructor's body would have called
    /// (`ScriptCallTarget::forwarded_method`), whose frame its side record names
    /// (`SidePayload::Forwarder`): the construction yields `this`, the receiver, whatever it returns.
    Forwarder,
    /// A native's call of JavaScript run frameless from the lane that called the native
    /// (`Vm::native_callback_in_lane`): its return ends that run with the value, which the
    /// native receives. Made a frame, it is the entry frame of the general loop that finishes
    /// it, which no pending call names.
    ReturnsToNative,
    /// `Generates` of a for-of step whose `done` and `value` reads its records make
    /// (the general step): a yield or return writes them to those reads' registers and
    /// the caller goes on past them, the result object unmade. Made a frame, it is `Generates`.
    StepReads(ForOfTest),
    /// A plain call of a non-suspending async function of the caller's program
    /// (`CallEntry::Settles`): its return resolves the promise the call made, which its side
    /// record keeps (`SidePayload::Settles`), and the call yields that promise. Made a frame, its
    /// pending call settles it (`PendingGeneralCall::completion`).
    SettlesPromise,
    /// A store's setter (`AccessorCall::store_setter`): the assignment yields the value
    /// stored, which its record's register still holds, whatever the setter returns. Made a
    /// frame, its pending call yields it the same way (`CallCompletion::Assigned`).
    Assigns,
    /// A proxy `get` trap (`AccessorCall::read_get_trap`): the read's value, once the
    /// target's invariants have checked it (`SidePayload::Trapped`); a read the target's
    /// changed shape now constrains returns from the trap's frame, whose pending call checks
    /// it in full (`CallCompletion::Trapped`).
    ReadsTrapped,
    /// A proxy `set` trap (`AccessorCall::store_set_trap`): `Assigns` for a trap whose
    /// result the target and a strict store accept, checked as `ReadsTrapped` is.
    AssignsTrapped,
    /// An array callback method's callback the lane runs for one element
    /// (`begin_array_iteration_in_lane`): its return steps the iteration `LaneStack::steps`
    /// keeps (`step_array_iteration_in_lane`). Made a frame, its pending call finishes the
    /// iteration on the native's path (`CallCompletion::ArrayStep`).
    ArrayStep,
    /// A Wasm call of a JavaScript-backed import (`WasmActivation::activate_import` in `wasm_calls`), of
    /// another program than its Wasm caller's: its return gives the caller the value's Wasm
    /// form and runs the caller's program and instance again, as its side record keeps them
    /// (`SidePayload::ToWasm`, `lane_complete_to_wasm`). Made a frame, its pending call converts the value
    /// (`CallCompletion::ToWasm`).
    ToWasm,
    /// A generator the lane resumed over its suspended frame's register file
    /// (`generator_windows`): its `yield` suspends it back into the record and its return
    /// completes it, the call yielding the step's iterator result, which only a step's
    /// `done` and `value` reads observe (`Vm::reused_iterator_result`). The activation's
    /// callee is the generator. Made a frame, its pending call completes the step
    /// (`CallCompletion::Generator`).
    Generates,
    /// `Generates` for a `yield*` step of a delegate generator: the step's fresh result goes to
    /// the delegating record's state register, which that record, made again, reads
    /// (`yield_star_in_lane`).
    Delegates,
    /// The async function or async generator a promise job resumed over its suspended frame's
    /// register file, the root of its lane run (`LaneRoot::Job`, `Vm::run_lane_job`): its
    /// `await` suspends it back into its owner (`await_in_lane`) and its return ends the run with
    /// the value, which the job delivers. No call record is its caller's. Made a frame, it is
    /// the entry frame of the general loop that finishes it, which no pending call names. The
    /// activation's callee is its owner.
    ResumesJob,
    /// `Generates` for a `Call` of a generator's `next` (`generator_windows::resume_called_generator`):
    /// the step's fresh iterator result goes to the call's register, as the native's call returns it.
    /// Made a frame, its pending call completes the step with a fresh result
    /// (`CallCompletion::Generator`).
    Steps,
    /// An async generator a `next` call resumed over its record's register file
    /// (`async_requests`): its `await` or `yield` suspends it back into its record, which
    /// awaits, and its return completes it; the call yields the request's promise, which
    /// `LaneStack::settling` keeps. The activation's callee is the generator. Made a frame, its
    /// pending call settles the request (`CallCompletion::AsyncRequest`).
    AsyncRequest,
}

/// What a leave is, which a leave word holds in its top two bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u64)]
pub enum ExitKind {
    /// At a caller PC.
    At,
    /// At a PC of an inlined frame's callee.
    Inlined,
    /// Into a native call's callee activation.
    Callee,
    /// At the body's entry, whose proof of its inputs failed.
    Entry,
}

/// Generated code reads this payload by field offset, and an image's code is compiled by a
/// different build than the runtime it links: the layout is declared, not left to the compiler.
#[repr(C)]
pub struct JsStepDispatch {
    /// The word-sized fields generated code reads by offset (`staged::js_step_head`); the stencils take
    /// their `JS_STEP_*` offsets from the same struct, and it is first so its offsets are the payload's.
    pub head: JsStepHead<Value>,
    pub program_id: ProgramId,
    pub frame: usize,
    pub allow_inline_calls: bool,
    pub start_pc: usize,
    pub native_registers: *mut Value,
    pub register_count: usize,
    /// Canonical receiver slot when `this` has already been initialized. Callouts
    /// may move frames or initialize a derived constructor, so refresh this before
    /// returning to generated code. Direct field reads do not cross a safepoint.
    pub fixed_this_slot: *const Value,
    /// Immutable function admitted with `residual` by `JsStepDispatch::with_function`.
    pub body: *const crate::bytecode::Function,
    /// A lane body's scratch window (`BodyRunContext::scratch`), where a leave inside an inlined
    /// callee writes the callee's registers.
    pub inlined: usize,
    /// The lowering line of the guard a lane body last left at, where its code was compiled
    /// for diagnostics (`VmFacts::diagnostics`); zero otherwise.
    pub exit_line: u64,
    /// The element read past a present dense element (`general_elements`).
    pub element_get: usize,
    pub layout_seen: u64, // `Heap::native_layout_epoch` at the last reread of the bases (`refresh_object_bases`); `u64::MAX`: never
    /// The VM whose bases the last reread read (`refresh_object_bases`), apart from `vm`, the VM whose storage the
    /// dispatch is bound to (`bind_lane_storage`): a region's dispatch refreshes its bases without that binding.
    pub bases_vm: usize,
    /// The VM's in-loop call targets (`Vm::in_loop_call_target`), which an inlined body's
    /// binding probes before its helper; an empty table where an eval binds no callee.
    pub call_targets: usize,
    /// Whether the host makes a strict function's terminal calls proper tail calls
    /// (`Host::proper_tail_calls`), which leaves its returning calls to their exact step.
    pub proper_tail_calls: u64,
    pub outcome: Option<JsNativeStep>,
    /// Past every word generated code reads: a feature's field leaves their offsets as they are.
    #[cfg(feature = "native-execution")]
    pub stop_pc: usize,
}

/// The most distinct places a body's leaves may go for them to be its specialization's
/// feedback; past them they are scattered.
pub const LANE_LEAVE_SITES: usize = 4;

/// Where a lane body leaves: at a PC of its own function, or at a PC of an inlined callee
/// whose activation the lane then makes (`Vm::body_inlined_activation_in_lane`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneExit {
    At(usize),
    Inlined {
        frame: usize,
        pc: u32,
    },
    Terminated,
    /// A native call made its callee's activation and the lane continues in it
    /// (`dispatch_fast::body_call_helper`).
    Callee,
    /// The activation completes with `value`, by the `Return` or the returning call at `pc`.
    Returned {
        pc: usize,
        value: Value,
    },
    /// The activation ends by the exception in `Vm::lane_raised`, raised at the record `pc`,
    /// which no native handler of its function took: the lane unwinds from there.
    Threw {
        pc: usize,
    },
    /// The entry's proof of its inputs failed before any instruction ran: the activation
    /// resumes at its first record, and a plan again proves no input contract.
    Entry,
    /// The call went through an entry cell that held the stub, so no body ran: the caller
    /// takes its general path at its own first record (`LANE_BODY_NOT_ENTERED`). Not a leave of
    /// any body: a loop or OSR root, whose entry proves its own inputs, never reads it as one.
    Stub,
}

/// The natives a `Call` site calls through the lean native row (`lane_call_in_place`), one
/// instantiation per row: the native is a constant of the handler, so the site's whole protocol is
/// the identity compare, the native's in-place body reading the call's window where it lies, and
/// the store of its value. No `native_call_miss` dispatch on the callee's record, no
/// `native_value_in_lane` match, no activation, root or stack guard: an in-place body runs no guest
/// code, raises nothing and observes no frame (`Vm::in_place_native_value`). Any other callee or
/// case takes `native_call_miss`, which makes the same in-place attempt first.
///
/// The rows are derived from the catalog, not listed: every native with an in-place family
/// (`in_place_natives::runs_no_guest_code`, the fact `IN_PLACE_FAMILIES` keeps per native) gets
/// one, in discriminant order, so a native that gains an in-place body gains its row.
pub const MAX_IN_PLACE_ROWS: usize = 256;

pub type Ip = *const LaneInstruction;

/// Whether a result register `a` returns from its frame (`RETURN_REGISTER`): the one test of that flag.
#[inline(always)]
pub const fn returns_from_frame_bits(a: u16) -> bool {
    a & crate::bytecode::RETURN_REGISTER != 0
}

impl LaneInstruction {
    /// The handler the lane dispatches the record to.
    #[inline]
    pub fn handler(&self) -> *const () {
        self.handler
    }

    /// Whether the record's result returns from its frame (`RETURN_REGISTER` in field `a`): the one test of that flag.
    #[inline(always)]
    pub const fn returns_from_frame(&self) -> bool {
        self.a & crate::bytecode::RETURN_REGISTER != 0
    }

    /// Gives a record outside every view (a tier prologue, a callback trampoline's) `handler`:
    /// no column holds its kind, and no reader asks it.
    #[inline]
    pub(in crate::vm) fn set_detached_handler(&mut self, handler: *const ()) {
        self.handler = handler;
    }

    /// A record outside every view (`set_detached_handler`) that runs `handler`.
    #[inline]
    pub const fn detached(
        handler: *const (),
        a: u16,
        operand: LaneOperand,
        call_link: u16,
    ) -> Self {
        Self {
            handler,
            a,
            b: 0,
            c: 0,
            call_link: std::cell::Cell::new(call_link),
            operand,
            mode: 0,
        }
    }
}

/// One instruction of a lane view. The first 16 bytes hold what every dispatch reads: the handler
/// and the three register fields, with the call link filling the word. Two records share a 64-byte
/// cache line. The operand and the fused `mode` word follow.
#[repr(C)]
pub struct LaneInstruction {
    /// The handler of the record's row, written only with its kind (`LaneRow`, `set_record_row`).
    pub(super) handler: *const (),
    pub a: u16,
    pub b: u16,
    pub c: u16,
    /// A call record's hint of the script call target cache entry that answered it last
    /// (`Vm::linked_script_call_entry`), which the record's next call tests first; `NO_CALL_LINK`
    /// for none. It fills the record's word, so every record keeps its size.
    pub call_link: std::cell::Cell<u16>,
    pub operand: LaneOperand,
    /// The runtime settings of a fused record (`staged::MODE_DEAD_FIRST`, `MODE_BACKWARD`, and the raw
    /// mask from `staged::RAW_SHIFT`), written by the fusion passes with its handler and read by the
    /// handler at run time. Zero for every other record, whose handlers ignore it.
    pub mode: u64,
}

/// The immediate, resolved by its role: a jump target becomes the byte
/// distance from the record, a constant index becomes the constant.
#[derive(Clone, Copy)]
pub union LaneOperand {
    pub imm: u32,
    /// Immutable candidates for a string selector, owned by the lane view.
    pub string_case_filter: *const StringCaseFilter,
    /// A `GetField` record's immediate and the receiver shape of its own-field hint
    /// (`LaneInstruction::field_hint`).
    pub field: FieldOperand,
    /// A call record's immediate and its read memo's slot (`CallOperand::memo`).
    pub call: CallOperand,
    pub jump: isize,
    pub constant: Value,
    /// The first record of a vector region: the region, which the view owns.
    pub region: *const VectorRegion,
}

macro_rules! miss_reasons {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub enum Miss { $($variant),+ }
        pub const MISS_NAMES: [&str; [$($name),+].len()] = [$($name),+];
    };
}

miss_reasons! {
    Form => "form",
    NoScriptHost => "no-script-host",
    CallConstructing => "call:constructing",
    WithScope => "with-scope",
    CallReturningNotAdmitted => "call:returning-not-admitted",
    Receiver => "receiver",
    Callee => "callee",
    CalleeDeclined => "callee:declined",
    EntryNotActivation => "entry-not-activation",
    NoActivationRoom => "no-activation-room",
    CallReadAnswer => "call:read-answer",
    Busy => "target-or-collection",
    Returning => "returning",
    ConstructNotConstructor => "construct:not-constructor",
    NoPlan => "no-plan",
    PlanNotAmortized => "plan:not-amortized",
    NativeNotNative => "native:not-native",
    NativeNotCompleted => "native:not-completed",
}

/// A lane's immutable record-range binding and its owning Host's resume operation.
/// Every context starts with this prefix, so nested runs can resume a different Host safely.
#[repr(C)]
pub struct LaneBinding {
    pub resume: unsafe fn(*mut ()),
    /// Drops what the context resolved under the collection epoch before
    /// (`retire_lane_binding`), for its owning Host.
    pub retire: unsafe fn(*mut ()),
    pub object_base: *const Object,
}

/// What a lane run starts from.
#[derive(Clone, Copy)]
pub enum LaneRoot {
    /// The VM frame the run continues, the innermost when it starts.
    Frame(usize),
    /// The activation of a promise job or a native generator step, which the lane runs
    /// frameless over its owner's record.
    Job(JobRoot),
}

/// The direct memory bytes behind the active function's memory register.
/// The view is resolved whenever that register can change under the lane:
/// at lane entry, when a lane call or return switches functions, and when
/// the binding instruction loads the register; no other lane instruction
/// writes it (see `LaneView`). The lane never collects, calls out or grows
/// memory, so the bytes stay alive, unborrowed and unresized at a stable
/// address. A memory the lane cannot borrow resolves to the empty view, on
/// which every access leaves the lane.
/// A carried value a record may leave unset: the accumulator after a record that produces
/// none, which only the record a producer falls through to reads, and a JavaScript view's
/// memory reach, which no JavaScript record reads. An unset slot costs its dispatch no
/// instruction; a reader gets one only where the view proves it was set.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Slot<T: Copy>(pub std::mem::MaybeUninit<T>);

impl Miss {
    /// How many reasons there are.
    pub const COUNT: usize = MISS_NAMES.len();
}

/// Reads and writes of the head's fields go through the head (`JsStepDispatch::head`).
impl Deref for JsStepDispatch {
    type Target = JsStepHead<Value>;
    #[inline]
    fn deref(&self) -> &JsStepHead<Value> {
        &self.head
    }
}

impl DerefMut for JsStepDispatch {
    #[inline]
    fn deref_mut(&mut self) -> &mut JsStepHead<Value> {
        &mut self.head
    }
}

impl Completion {
    /// Whether an activation completing so carries a payload in its side record (`SidePayload`).
    #[inline]
    pub fn carries_payload(self) -> bool {
        matches!(
            self,
            Self::Forwarder
                | Self::SettlesPromise
                | Self::AsyncRequest
                | Self::ToWasm
                | Self::ReadsTrapped
                | Self::AssignsTrapped
        )
    }
}

impl ExitKind {
    #[inline]
    pub const fn word(self, place: u64) -> u64 {
        (self as u64) << Self::SHIFT | place
    }
}

impl ExitKind {
    pub const KINDS: [Self; 4] = [Self::At, Self::Inlined, Self::Callee, Self::Entry];
    pub const SHIFT: u32 = u64::BITS - Self::KINDS.len().trailing_zeros();
}

impl<T: Copy> Slot<T> {
    #[inline(always)]
    pub const fn of(value: T) -> Self {
        Self(std::mem::MaybeUninit::new(value))
    }
}

/// The bits a loop site's address spans: the record keeps its low 16 bits in `a`, the next in `b`,
/// the next in `c`, and the rest must be zero (`set_loop_site`).
pub const LOOP_SITE_B_SHIFT: u32 = 16;
pub const LOOP_SITE_C_SHIFT: u32 = 32;

impl LaneInstruction {
    /// The loop site of a loop's backward jump record (`set_loop_site`): its address, split over
    /// `a`, `b` and `c`, which a jump record leaves unused, so the operand keeps the jump's distance.
    #[inline(always)]
    pub fn loop_site(&self) -> &LoopSite {
        let address = u64::from(self.a)
            | u64::from(self.b) << LOOP_SITE_B_SHIFT
            | u64::from(self.c) << LOOP_SITE_C_SHIFT;
        // SAFETY: `install_loop_sites` writes the address of a live site of the view, which holds this record.
        unsafe { &*(address as usize as *const LoopSite) }
    }
}

/// The site whose header record is at `ip` (`LoopSite::hookable`): the header's `call_link`
/// is the distance, in records, to the site's backward jump, whose operand is the site
/// (`install_loop_sites`). A held header's jump still holds it: retiring the site gives the
/// header its own handler back first (`loop_retire_in_lane`).
///
/// # Safety
/// `ip` is a held header record of a live view.
#[inline(always)]
pub unsafe fn loop_header_site(ip: *const LaneInstruction) -> *const LoopSite {
    // SAFETY: the jump lies `call_link` records past its header in the same view.
    unsafe { (*ip.add(usize::from((*ip).call_link.get()))).loop_site() }
}
