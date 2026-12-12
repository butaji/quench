//! Direct calls: callees bound at a site, call entries, call code and parameter homes.

use super::*;
use crate::vm::pinned::Pinned;

/// An admitted callee, by its value, in the collection epoch it was admitted in: its native
/// entry, its closure's dense capture slots and whether they take direct writes, its function
/// (low 32 bits), register count and parameter count (the next 16 bits each), and
/// how it binds `this`.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct FramelessCallEntry {
    pub callee: u64,
    pub epoch: u64,
    pub code: u64,
    pub capture_values: u64,
    pub capture_len: u64,
    pub capture_stores: u64,
    pub meta: u64,
    pub this: u64,
    /// Whether `new` may construct with it in place (`Vm::inline_constructible`).
    pub constructs: u64,
}

/// Binding time of a callee: a published closure, whose identity the call compares, or a
/// static body whose actual closure and environment are admitted at the call. Function
/// bindings are accepted for verified plain bodies with explicit restart or exact-state
/// recovery. A forwarded binding is a closure the site called through a native that
/// forwards its receiver as the callee (`Function.prototype.call`, `Vm::forwarded_call`):
/// the call guards the native's identity too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalleeBinding {
    Identity(Value),
    Function,
    Forwarded { through: Value, callee: Value },
}

/// A callee a lane body calls by its compiled entry (`lane_region`'s direct call): the
/// target the lane would activate, fixed by the callee's identity, which the call guards,
/// and its specialized body. The caller's body owns it.
#[derive(Clone)]
pub struct DirectCallee {
    pub target: ScriptCallTarget,
    /// The callee's published body (`LaneBody::Specialized`): the caller's code calls its entry,
    /// so the caller retires with it, at a shape compaction (`LaneMethod::names_shapes`) or at
    /// a lifecycle edge (`ProgramStore::retire_dead_native_calls`).
    /// `None` where the call runs what the callee's `cell` holds then, as a call of the function itself.
    pub method: Option<Rc<PublishedLaneMethod>>,
    /// Pins the exact entry embedded by the caller, including recovery after retirement.
    pub body: Option<Rc<LaneMethod>>,
    /// The caller's call record, which the callee's activation returns to.
    pub call: usize,
    /// The caller's base instruction pointer (its view's records), which the callee's header saves for the return.
    pub caller_base: usize,
    pub cell: usize,
    pub callee: Value,
    pub registers: u16,
    /// The global object a sloppy callee binds for an `undefined` or `null` receiver, which
    /// binds a direct object itself (`receiver_this_in_lane`); `None` for a strict callee, which
    /// takes any receiver as it is.
    pub sloppy: Option<Value>,
    /// An arrow, which binds no receiver: its body reads its environment's `this`, so a call
    /// passes the deleted marker (`body_call_helper`). Only BaseJIT's direct rows call one.
    pub lexical: bool,
    /// The callee's dense capture slots (`EnvironmentSlots::native_dense_view`).
    pub capture_values: *const Value,
    pub capture_len: usize,
    /// Whether those slots admit every direct store (`dispatch_fast::capture_stores`).
    pub capture_stores: bool,
    /// For a construction site, the forwarding constructor whose activation the call skips:
    /// `callee` is that constructor, which the call guards, and `target` its forwarded
    /// initializer, which runs with the receiver the constructor's plan allocates and
    /// whose result the construction ignores (`construct_keeping_activation_in_lane`).
    pub forwarder: Option<SkippedForwarder>,
    /// The closure of the function the site calls now and its capture word, which a u-jit call reads at run time.
    pub bound: BoundClosure,
}

/// A direct call's closure and capture word (`DirectCallee::bound`): its own `callee` and captures, until the site's
/// helper call resolves another closure of the same function and rebinds them (`direct_callee::rebind_closure`), so a
/// closure made per call of the caller misses once, not per call. `read` says the code reads them (a Cranelift call
/// guarded by them, `call_frames::EmitFrame::rebinds`). A collection unbinds a dead closure (`unbind_dead`): the words
/// then name none, never a reused locator, and the next call misses once and rebinds.
#[derive(Clone, Default, Debug)]
#[repr(C)]
pub struct BoundClosure {
    pub callee: std::cell::Cell<u64>,
    pub captures: std::cell::Cell<u64>,
    pub read: std::cell::Cell<bool>,
}

impl BoundClosure {
    pub fn new(callee: u64, captures: u64) -> Self {
        Self {
            callee: std::cell::Cell::new(callee),
            captures: std::cell::Cell::new(captures),
            read: std::cell::Cell::new(false),
        }
    }

    /// Unbinds the closure if `live` says it died (`Value::DELETED` names no closure).
    pub fn unbind_dead(&self, live: &impl Fn(Value) -> bool) {
        if self.callee.get() != Value::DELETED.to_bits()
            && !live(Value::from_bits(self.callee.get()))
        {
            self.callee.set(Value::DELETED.to_bits());
        }
    }
}

/// What a leaf's records read of the context its call runs them in (`leaf_body`), which is
/// what the call makes its own and its return restores: the forms of its call
/// (`script_call_leaf_prove_miss`), its entry (`CallEntry::leaf`) and its return records
/// (`LaneView::specialize_leaf_returns`). `NOT_LEAF` is a record of no leaf's records.
/// The forms are the staged leaf row's (`staged::call_leaf`), the one definition every tier reads.
pub type LeafForm = crate::staged::call_leaf::LeafForm;

/// An error, or a panic to resume once compiled frames are gone.
pub enum Raised {
    Error(JsError),
    Panic(Box<dyn std::any::Any + Send>),
}

pub struct ReferenceCallSiteDiagnostics {
    pub function: usize,
    pub pc: usize,
    pub counts: std::cell::Cell<ReferenceCallSiteCounts>,
    pub targets: std::cell::RefCell<Vec<ReferenceCallTargetCounts>>,
}

/// How a call of a `ScriptCallTarget` binds `this`, one byte so the entry stays one cache
/// line: the receiver as is (strict), the receiver boxed or the global for nullish
/// (sloppy), or for an arrow its environment's `this` (`ScriptCallTarget::lexical_this`),
/// or the caller's receiver when its environment binds none. An arrow whose binding is
/// still uninitialized (before `super()`) is never resolved, and an initialized binding
/// never changes.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ThisBinding {
    Sloppy = 0,
    Strict = 1,
    Lexical = 2,
    CallerReceiver = 3,
}

/// The indirect site of a `Call::Reference` (`indirect::site`): its table binding, its type
/// index, that type's canonical word and the artifact's site id.
#[derive(Clone, Copy)]
pub struct IndirectSite {
    pub table: u32,
    pub signature: u32,
    pub canonical: u32,
    pub site: u32,
}

#[derive(Clone, Copy, Default)]
pub struct ReferenceCallSiteCounts {
    pub total: u64,
    pub native: u64,
    pub fallback: u64,
    pub same_artifact_direct: u64,
}

#[derive(Clone, Copy, Default)]
pub struct ReferenceCallTargetCounts {
    pub function: usize,
    pub total: u64,
    pub native: u64,
    pub same_artifact_native: u64,
}

/// What a region's published code owns of its calls: those it runs as their callees' rows (the
/// frames a leave inside one recovers, over registers past its function's own, and the room that
/// recovery needs), the callees it calls by their entries and the records its direct rows read,
/// which its code must not outlive, and the invalidation word its rows read where a call may have
/// changed a fact they fold. A collection that frees a callee it names retires the code
/// (`ProgramStore::retire_dead_native_calls`).
#[derive(Default)]
pub struct CallCode {
    pub inlined: Vec<InlinedCall>,
    pub direct: Box<[DirectCallee]>,
    pub records: Vec<Pinned<CallRecord>>,
    /// The callees its records were rebound to after their planned closure's guard missed
    /// (`dispatch_fast::rebind_region_call`): each record's descriptor word names one of these, which
    /// stay allocated for the code's life, as a frame running an earlier one keeps reading it.
    pub rebound: std::cell::RefCell<Vec<Pinned<DirectCallee>>>,
    /// The callee identities its entry checks once (`Held::Captured`): code that names one by a constant, so its
    /// death retires the code. Any other callee a record names is guarded at each call (`names_dead`).
    pub held: Box<[u64]>,
    /// The registers of the function the region belongs to: its inlined callees' follow them.
    pub caller_registers: u16,
    pub recovery: LaneRecoverySpace,
    pub invalidation: Invalidation,
}

/// A call record's operand: its immediate, and the slot of `LaneStack::resolved.read_memos` its read
/// memo was made in (`memoize_read_in_lane`), `NO_READ_MEMO` before its first. The slot is the
/// site's alone until the table refills (`READ_MEMOS`), so which sites keep a memo does not
/// depend on where their records lie.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct CallOperand {
    pub imm: u32,
    pub memo: u32,
}

/// The row of the last indirect target the lane made: the record after the target, the register
/// and reference it wrote, and the row's entry and instance (`TableTarget`). A reference call
/// that is that record, reading that register and reference, takes its callee from the row.
#[derive(Clone, Copy)]
pub struct IndirectSlot {
    pub next: Ip,
    pub register: u16,
    pub reference: u64,
    pub entry: u32,
    pub instance: u64,
}

/// A running leaf call (`CallEntry::Leaf`): what its activation would hold that the context
/// does not. The context's registers and records are the callee's; what its form makes its
/// own (`LeafForm`) of the receiver and environment is the callee's, the rest the caller's.
/// Laid out as the staged leaf row's record (`staged::call_leaf::LEAF_*_AT`), which writes
/// it at the call (`enter_leaf`) and reads it at the return (`complete_leaf`).
#[derive(Clone, Copy)]
#[repr(C)]
pub struct LeafCall {
    /// The call record, null while no leaf runs.
    pub call: Ip,
    pub caller_registers: Registers,
    pub caller_base: Ip,
    /// The target the call resolved, which stays in its cache while the leaf runs: a resolution
    /// inside a leaf makes the leaf its activation first (`script_target_in_in_lane`).
    pub target: *const ScriptCallTarget,
    /// The values the call passed, which its activation records.
    pub argc: u16,
    /// The form the call ran as, which decides what its activation takes from the caller
    /// (`materialize_leaf_in_lane`): a published body's entry (`enter_cell_body_in_lane`) runs as `CONTEXT_LEAF`.
    pub form: LeafForm,
    /// The caller's program, for a leaf of another program (`cross_leaf_call_in_lane`), which
    /// its return enters again; `None` for one of the caller's own.
    pub caller_program: Option<ProgramId>,
}

/// How a plain lane call enters a frameless target (`ScriptCallTarget::entry`), one byte so the
/// call tests it once. The kinds exclude each other: a body that is one read keeps nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CallEntry {
    /// Its activation holds its registers alone (`activate_in_lane`).
    Activates,
    /// It keeps the values it was passed for a forwarded `arguments`
    /// (`CallPlan::forwards_arguments`, `activate_keeping_in_lane`).
    Keeps,
    /// It keeps them, and its rest parameter, in the register after the others, starts as
    /// the array of those past the others (`activate_keeping_in_lane`).
    Gathers,
    /// Its body is one returning `GetField` (`returning_kind` of its first instruction),
    /// whose hit a call answers without activating it (`call_read_in_lane`).
    Reads,
    /// It needs a VM frame (`CallPlan::registers_only` fails, or its view has no
    /// activation): a call takes `frame_call_in_lane`. Only the cache and the call's own
    /// out-of-line form see such a target (`script_target_in_lane` leaves it out).
    Frame,
    /// Its body reads a field of `this` or a parameter, then an element of that by a
    /// parameter, and returns it (`element_read_body`), which a call answers likewise.
    ReadsElement,
    /// Its body returns a call of a method of a field of `this` or a parameter with its
    /// parameters in order (`forwarding_read_body`), which a call answers where that method
    /// is a `Reads` or `ReadsElement` target whose read hits.
    ForwardsRead,
    /// Its body returns one of its captures (`capture_read_body`), as a bundler's export
    /// getter `() => binding` compiles, which a call answers by reading the capture.
    ReadsCapture,
    /// Its body returns its `this` (`this_read_body`), as `get self() { return this; }`
    /// compiles, which a call answers with the receiver it binds.
    ReadsThis,
    /// It keeps frame locals and makes closures (`CallPlan::environment_activation`): its
    /// activation's window holds its environment and locals after its registers
    /// (`activate_environment_in_lane`). Only a plain call activates it.
    Environment,
    /// An async function whose body never suspends, laid out as its registers
    /// (`CallPlan::settles_registers_only`): only a plain call of its own program activates
    /// it (`script_call_settles_miss`), whose promise its return settles
    /// (`Completion::SettlesPromise`).
    Settles,
    /// Its body is a leaf (`leaf_body`): a plain call of its own program runs its records on
    /// a window of the lane stack without an activation (`script_call_leaf_prove_miss`), which
    /// anything observing activations makes first (`materialize_leaf_in_lane`). Any other
    /// call activates it as `Activates`.
    Leaf,
    /// A leaf whose records read its captures and not its receiver (`CAPTURE_LEAF`), so its
    /// call makes the context's environment its own, which its return restores.
    CaptureLeaf,
    /// A leaf whose records read its receiver (`CONTEXT_LEAF`), so its call makes the
    /// context's receiver and environment its own, which its return restores.
    ContextLeaf,
    /// A leaf whose records read its receiver and not its captures (`THIS_LEAF`), so its
    /// call binds the receiver, which its return restores, and keeps the caller's environment.
    ThisLeaf,
    /// A proven conditional append to a captured binding, completed without activation
    /// (`capture_append::run`).
    AppendsCapture,
}

impl CallCode {
    /// Releases the capacity its vectors hold past their length (`LaneDependencies::trim`).
    #[inline]
    pub fn trim(&mut self) {
        self.inlined.shrink_to_fit();
        self.records.shrink_to_fit();
    }

    /// Whether the code names a callee `live` says died.
    #[inline]
    pub fn names_dead(&self, live: impl Fn(Value) -> bool) -> bool {
        if self.names_dead_or_unpublished(&live) {
            return true;
        }
        if self.constant_callee_dead(&live) {
            return true;
        }
        self.rebound
            .borrow()
            .iter()
            .filter(|callee| !live(callee.callee))
            .for_each(|callee| self.unbind_callee(callee.callee.to_bits()));
        false
    }

    /// Whether an inlined or direct callee `live` says died, or a direct method is unpublished.
    fn names_dead_or_unpublished(&self, live: &impl Fn(Value) -> bool) -> bool {
        names_dead_callee(&self.inlined, &[], live)
            || self.direct.iter().any(|callee| {
                callee
                    .method
                    .as_ref()
                    .is_some_and(|method| !method.is_published())
            })
    }

    /// Whether a planned callee `live` says died is named by constants: its death retires the code.
    /// A planned callee whose site has no record is named by constants (a Cranelift region's guard and capture
    /// words), as is one an entry check holds. One whose code reads its closure from its bound words
    /// (`BoundClosure::read`) was unbound instead (`unbind_callee`).
    fn constant_callee_dead(&self, live: &impl Fn(Value) -> bool) -> bool {
        self.direct
            .iter()
            .filter(|callee| !live(callee.callee))
            .any(|callee| {
                let word = callee.callee.to_bits();
                if self.held.contains(&word) {
                    return true;
                }
                if callee.bound.read.get() {
                    return false;
                }
                if !self
                    .records
                    .iter()
                    .any(|record| record.call == callee.call as u64)
                {
                    return true;
                }
                self.unbind_callee(word);
                false
            })
    }

    /// Unbinds the records that call `word`. A dead callee a record's guard compares at each call only
    /// unbinds that record: its row misses from then on (`Value::DELETED` names no closure) and the
    /// helper rebinds it to the next closure it calls (`dispatch_fast::rebind_region_call`).
    fn unbind_callee(&self, word: u64) {
        for record in self.records.iter().filter(|record| record.callee == word) {
            // SAFETY: the records are read in place by the code on this thread, which no collection runs inside.
            unsafe {
                (*std::ptr::from_ref(&**record).cast_mut()).callee = Value::DELETED.to_bits()
            };
        }
    }
}

/// The `abi` of a record whose artifact cannot be called natively by another instance's code: its
/// memory can change length under a caller that does not pass the current one.
pub const ABI_NOT_DIRECT: u64 = u64::MAX;

/// Where a parameter lives in an environment window: its local among the window's locals, or,
/// for a parameter a closure captured once the window's environment exists, its slot there. A
/// captured parameter rides the window's locals until a closure makes the environment, which takes
/// it over (`window_environment`).
#[derive(Clone, Copy)]
pub enum ParameterHome {
    Local(*mut Value),
    Environment(Value, usize),
}

impl ParameterHome {
    /// The home of parameter `slot` of `function` in the window whose entries start at `entries`.
    ///
    /// # Safety
    /// `entries` starts the entries of a live environment window of `function`
    /// (`activate_environment_in_lane`), which holds a local for each of its slots.
    pub unsafe fn of(entries: *mut Value, function: &Function, slot: usize) -> Self {
        // SAFETY: as the caller guarantees.
        let environment = unsafe { *entries.add(usize::from(WINDOW_ENVIRONMENT)) };
        if !environment.is_deleted() && function.local_slot_uses_environment(slot) {
            return Self::Environment(environment, slot);
        }
        // SAFETY: as above.
        Self::Local(unsafe { entries.add(usize::from(WINDOW_LOCALS) + slot) })
    }

    /// Stores `value` to the parameter's binding, an environment's after its barrier.
    pub fn write(self, vm: &mut Vm, value: Value) {
        match self {
            // SAFETY: a local of a live window.
            Self::Local(binding) => unsafe { *binding = value },
            Self::Environment(environment, slot) => {
                vm.heap.remember_cell(environment);
                if let Some(binding) = vm.heap.environment_slot_mut(environment, slot) {
                    *binding = value;
                }
            }
        }
    }
}

impl ParameterHome {
    /// The parameter's binding as it stands, `DELETED` for one not initialized.
    #[inline]
    pub fn read(self, heap: crate::vm::tier_queries::HeapReads<'_>) -> Value {
        match self {
            // SAFETY: a local of a live window.
            Self::Local(binding) => unsafe { *binding },
            Self::Environment(environment, slot) => heap
                .environment_slot(environment, slot)
                .unwrap_or(Value::DELETED),
        }
    }
}
