//! Callbacks and native entries: trampolines, lane callbacks and entry cells.

use super::*;
use quench_rows::Lattice;
use quench_rows::specialization::{SiteFact, Specialization};

/// A native a lane called from its running frame after its activations became frames
/// (`call_native_in_lane`): the lane's `LaneContext`, the call's record and the frame count the
/// native runs at. A JavaScript call the native makes while all three still hold runs as an
/// activation of that lane (`Vm::native_callback_in_lane`).
#[derive(Clone, Copy)]
pub struct LaneNativeCall {
    pub cx: *mut (),
    pub call: Ip,
    pub frames: usize,
}

/// What the tier finds in a function at its entries. Each fact depends only on the function and
/// its own program, which never change, so it is derived once per function
/// (`ProgramStore::js_entry_facts`).
#[derive(Default)]
pub struct JsEntryFacts {
    /// Whether the function is a numeric tier candidate (`function_candidate`); only such a
    /// function enters native code at its entry.
    pub candidate: bool,
}

/// What a function's native callers read to enter its lane body: the entry (the stub where no
/// body is published or it retired) and the body's own recovery space, which it is stored in
/// once, per function, at a stable address (`LaneView::entry_cell`).
///
/// Two 64-byte lines whose every offset is the designed cell's (`staged::call::ENTRY_CELL`, asserted
/// below): `entry` 0, `body` 8, `facts` 16, `recovery` 24, `counters` 32, `scalar` 40, `rows` 48,
/// `proven` 56, `numbers` 64, `uses_this` 72, `invalidation` 80, `proven_entry` 88, `proven_body` 96.
/// Writers: `entry`, `scalar`, `recovery`, `body`, `rows`, `proven`, `numbers`, `uses_this`, `invalidation`, `proven_entry` and `proven_body` by `publish`/`withdraw`;
/// `facts` once per function (`set_facts`); `counters` only on cold paths (completion evidence).
#[repr(C, align(64))]
pub struct EntryCell {
    pub entry: std::cell::Cell<usize>,
    /// The address of the published body (`LaneMethod`), which the view keeps until it drops
    /// (`LaneView::pinned`): a leave inside a call through the cell recovers through it.
    pub body: std::cell::Cell<usize>,
    /// The function's registers, room, parameters and entry kind (`CellFacts`), which a native
    /// call's admission reads.
    pub facts: std::cell::Cell<u64>,
    /// The address of the published body's `LaneMethod::recovery_space` (`NO_RECOVERY` for the stub).
    pub recovery: std::cell::Cell<usize>,
    /// Per installed body, completions (including raised runs) in the high
    /// half and leaves in the low half. Publication resets both together.
    pub counters: std::cell::Cell<u64>,
    /// The address of the published body's scalar entry (`LaneMethod::scalar_address`), which a native
    /// caller whose arguments are proved numbers calls instead of `entry`: it takes the numbers in
    /// registers and pushes no frame. The stub where the body has none or retired.
    pub scalar: std::cell::Cell<usize>,
    /// The address of the published b-jit body's row entry (`LaneMethod::rows_address`), which a
    /// b-jit direct call row calls instead of `entry`; 0 where the body has none or retired.
    pub rows: std::cell::Cell<usize>,
    /// The address of the published b-jit body's proven-arguments row entry (`RowEntries::proven`): `entry_rows` past
    /// its Number guards. A direct row calls it only where `numbers` is covered by the call's proven arguments.
    pub proven: std::cell::Cell<usize>,
    /// The parameter registers whose Number guards `proven` skips (`RowEntries::numbers`).
    pub numbers: std::cell::Cell<u64>,
    /// Whether the body reads its `this` from the context header (`RowEntries::uses_this`).
    pub uses_this: std::cell::Cell<u64>,
    /// The address of the published body's invalidation word (`LaneMethod::invalidation`), which a direct
    /// call's frame records in `LaneStack::invalidation_table` and its return reads. It outlives the
    /// publication: a frame of a retired body keeps reading it, so `on_retire` does not clear it.
    pub invalidation: std::cell::Cell<usize>,
    /// The address of the published body's proven entry (`LaneMethod::proven_address`), which a direct call calls
    /// instead of `entry` where its arguments have the entry types the body names (`LaneMethod::entry_param_types`),
    /// and the body it belongs to is the one the call pinned (`proven_body`). Zero where the body has none or retired.
    pub proven_entry: std::cell::Cell<usize>,
    /// The address of the body `proven_entry` belongs to (`Rc::as_ptr`), so a call takes it only for the body whose
    /// parameter types its caller proved (`DirectCallee::body`).
    pub proven_body: std::cell::Cell<usize>,
    /// Tracks whether this cell is still alive so retired publications never dereference a dropped cell.
    pub alive: std::rc::Rc<std::cell::Cell<bool>>,
}

impl Drop for EntryCell {
    fn drop(&mut self) {
        self.alive.set(false);
    }
}

/// A lane body's entry: (context, receiver, capture word, registers) -> (status, result word).
pub type BodyEntry = unsafe extern "C" fn(*mut CallContext, u64, u64, *const u64) -> BodyReturn;

/// The return trampoline of the native callbacks pushed as plain activations
/// (`LaneStack::push_callback_header`), as JSC and V8 return into native code through a return
/// thunk. A callback's header names `records[0]` as its call record and `result` as its
/// caller's registers, so the plain return (`return_from_in_lane`) writes the value into `result`
/// and resumes at `records[1]`, whose handler (`callback_trampoline_returned`) ends the run: the
/// plain return makes no test of its own for a callback. `call` and `caller_registers` are the
/// innermost callback's own, which that handler and a spill (`LaneStack::spill_plain`) read.
#[repr(C)]
pub struct CallbackTrampoline {
    pub records: [LaneInstruction; 2],
    /// The array steps' pair (`array_steps::array_step_returned`): an in-lane array step's
    /// callback header names `steps[0]` as its call record and `result` as its caller's
    /// registers, so its plain return resumes at `steps[1]`, which steps the innermost
    /// iteration. Steps nest over plain activations, so their own call record, caller
    /// registers and base live in their entries (`LaneArrayStep`), not here.
    pub steps: [LaneInstruction; 2],
    pub result: std::cell::Cell<Value>,
    pub call: std::cell::Cell<Ip>,
    pub caller_registers: std::cell::Cell<Registers>,
}

/// The activations below a callback a deferred native runs in the lane
/// (`Vm::deferred_callback_in_lane`): they are the native's caller's, whose pending calls and
/// executing program are the lane's outer ones, not the callback's.
#[derive(Clone, Copy)]
pub struct NativeBoundary {
    /// The callback's activation: those before it are the caller's.
    pub activation: usize,
    pub pending: *mut Vec<PendingGeneralCall>,
    pub executing: *mut crate::vm::dispatch_frame::ExecutingProgram,
    pub deferred: DeferredLaneCall,
    /// The promise natives running when the callback began (`active_native`): the native
    /// caller's, which its activations' frames move; those the callback starts keep theirs.
    pub natives: usize,
}

/// The verified Number result's machine view in the common native result word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeNumberResult {
    Int32,
    Float64,
}

/// What a lane body returns in two registers: its status and its result word.
#[repr(C)]
pub struct BodyReturn {
    pub status: u32,
    pub value: u64,
}

/// A `PreparedShape`'s callback pushed as a plain activation (`LaneStack::push_callback_header`),
/// made once per shape: the header `push_plain` writes, whose call record and caller registers
/// are the return trampoline's (`CallbackTrampoline::bind`), its program, and the callback's
/// own call record and caller registers, which the trampoline takes at each push.
#[derive(Clone, Copy)]
pub struct CallbackHeader {
    pub plain: crate::staged::protocol::PlainHeader<u64>,
    pub program: u64,
    pub call: Ip,
    pub caller_registers: Registers,
}

/// What entering an activation of a `PreparedShape` for one receiver reads
/// (`enter_prepared_in_lane`): the shape's window layout and the target's view, environment and
/// captures.
#[derive(Clone, Copy)]
pub struct PreparedEntry {
    pub view: *const LaneView,
    pub env: Value,
    pub capture: *const usize,
    pub this: Value,
    pub registers: usize,
    pub passed: u16,
    pub argc: u16,
    pub keeps: bool,
    pub size: usize,
    pub program: ProgramId,
    pub function: u32,
}

/// The activation a region's parked dispatch was bound for: its VM, program and function,
/// its VM frame (by index and by the frame's own address, which a pop and push at the same
/// index changes), the lane context and register file, and whether the program runs
/// specialized. An entry of the same activation (a loop entered again by an outer loop of
/// the same frame, the case region entry costs most in) finds its frame, register and local
/// words, `this` slot and capture view as they were: the run binds only what changes between
/// runs, about a tenth of a full rebind.
#[derive(Clone, Copy)]
pub struct EntryStamp {
    pub vm: usize,
    pub program: ProgramId,
    pub function: u32,
    pub frame: usize,
    pub frame_record: usize,
    /// The frame's locals' storage, which a frame's locals keep while the frame lives.
    pub locals: usize,
    pub lane_context: usize,
    pub registers: usize,
    /// Whether the program runs specialized (fixed for a program).
    pub specialized: bool,
    /// The capture view the window's captures word was last bound to (`captures_key`): an entry
    /// rebinds it only where this changed. Not part of the activation's identity (`binds`).
    pub captures: (usize, u64),
}

/// The instruction transition that returns from native code to the ordinary frame loop. Its `StepResult` is already executed,
/// so the dispatcher consumes it instead of replaying the bytecode.
pub struct JsNativeStep {
    pub instruction_pc: usize,
    #[cfg_attr(not(feature = "native-execution"), allow(dead_code))]
    pub next_pc: usize,
    pub result: Result<crate::vm::StepResult, JsError>,
}

/// What a native's loop of calls of one callee with one receiver from the lane that called
/// it proves once (`Vm::prepare_lane_callback`), as JSC's `CachedCall` links its callee once
/// per loop: the lane, the native's site in it and the context its caller resumes with, the
/// callee's frameless target and the `this` it binds, resolved under `epoch`, the native
/// stack the calls run on and the pending calls their frames would take. Each call
/// (`Vm::call_prepared_lane`) tests only what the native's own steps between calls can
/// change, and leaves any other call to `Vm::call_value`.
pub struct PreparedLaneCallback {
    pub cx: *mut LaneContext,
    pub site: LaneNativeCall,
    pub receiver: Value,
    pub target: ScriptCallTarget,
    pub this: Value,
    /// Valid while `target` holds: a collection retires it (`Validity::until_collection`).
    pub valid: Rc<crate::code_dependencies::Validity>,
    /// The lane's context as the native's caller left it, which a callback that leaves the
    /// lane restores (`restore_context_in_lane`). It holds no drop glue.
    pub caller: LaneContext,
    /// The activation calls passing its argument count push, made once (`PreparedShape`).
    pub shape: Option<PreparedShape>,
    pub pending: Vec<PendingGeneralCall>,
    /// The executing program the calls' frames would take, which the context names with
    /// `pending` from the first call to the loop's end (`Vm::call_prepared_lane`).
    pub executing: crate::vm::dispatch_frame::ExecutingProgram,
    pub _stack: crate::stack::StackGuard,
}

/// The kinds of operand a site met where its quickened int32 handler declined, as a set of bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct OperandKinds(pub u8);

/// The kinds a site met form a bit set: `join` is their union, `meet` the kinds both met.
impl Lattice for OperandKinds {
    /// Every kind: the site's byte is `Dyn`.
    const TOP: Self = Self(u8::MAX);
    /// No kind: a site that never declined its int32 handler.
    const BOTTOM: Self = Self::NONE;

    #[inline]
    fn join(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    fn meet(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}

impl CallbackTrampoline {
    /// A trampoline no handler is bound to yet (`bind`), which no header names.
    pub fn new() -> Self {
        let record = || LaneInstruction {
            handler: std::ptr::null(),
            operand: LaneOperand { imm: 0 },
            a: CALLBACK_RESULT,
            b: 0,
            c: 0,
            mode: 0,
            call_link: std::cell::Cell::new(NO_CALL_LINK),
        };
        Self {
            records: [record(), record()],
            steps: [record(), record()],
            result: std::cell::Cell::new(Value::UNDEFINED),
            call: std::cell::Cell::new(std::ptr::null()),
            caller_registers: std::cell::Cell::new(Registers(std::ptr::null_mut())),
        }
    }
}

impl Default for CallbackTrampoline {
    fn default() -> Self {
        Self::new()
    }
}

/// The register of the trampoline's window (`CallbackTrampoline::result`) a callback's return
/// writes: its call record's `a`, a result register (no `RETURN_REGISTER`), so the plain return
/// takes it as any call's.
pub const CALLBACK_RESULT: u16 = 0;

impl JsEntryFacts {
    #[inline]
    pub fn of(program: &ResidualProgram, function: &Function, priced: bool) -> Self {
        let has_calls = function.instructions().any(|instruction| {
            instruction.op().control_flow_layout() == crate::bytecode::ControlFlowLayout::Call
        });
        Self {
            candidate: function_candidate(function, program)
                && (!priced || has_calls || pays_native_entry(function)),
        }
    }
}

impl OperandKinds {
    /// A site that never declined its int32 handler.
    pub const NONE: Self = Self(0);
    /// An element access met a present dense element (`GetIndex`, `SetIndex`).
    pub const DENSE: Self = Self(1 << 6);
    /// An element read met a number of a typed array.
    pub const TYPED: Self = Self(1 << 7);

    /// The kinds a site's specialization names: the bits of a `SiteFact::Operands` fact, `NONE` for any other fact.
    /// `None` where the fact names a class past the byte (a constant on the left, bit 8): the byte cannot hold it, so the caller takes
    /// its generic variant rather than a narrowed set.
    pub fn of_specialization(specialization: &Specialization) -> Option<Self> {
        Self::from_fact(specialization.fact())
    }

    fn from_fact(fact: SiteFact) -> Option<Self> {
        match fact {
            SiteFact::Operands(bits) => u8::try_from(bits).ok().map(Self),
            SiteFact::Shape(_) | SiteFact::Target(_) | SiteFact::Range { .. } | SiteFact::Form(_) | SiteFact::IntKinds(_) | SiteFact::Args(_) | SiteFact::Decoded => {
                Some(Self::NONE)
            }
        }
    }
}

impl JsEntryFacts {
    /// Whether every fact is unset (`Self::default`).
    #[inline]
    pub const fn is_unset(&self) -> bool {
        !self.candidate
    }
}

impl EntryCell {
    /// Start a new publication with neither completions nor leaves.
    pub fn reset_evidence(&self) {
        self.counters.set(0);
    }

    /// Completions and leaves since this body was published.
    #[inline]
    pub fn evidence(&self) -> (u64, u64) {
        EVIDENCE.unpack(self.counters.get())
    }

    #[inline]
    pub fn note_completions(&self, runs: u64) -> u64 {
        self.record_runs(runs, 0).0
    }

    #[inline]
    pub fn note_leave(&self) -> (u64, u64) {
        self.record_runs(0, 1)
    }

    #[inline]
    fn record_runs(&self, completed: u64, left: u64) -> (u64, u64) {
        let word = EVIDENCE.add(self.counters.get(), completed, left);
        self.counters.set(word);
        EVIDENCE.unpack(word)
    }
}

pub const JIT_NATIVE_ENTRY_SAMPLE_INTERVAL: u64 = 256;

impl EntryCell {
    #[inline]
    pub fn stub() -> usize {
        entry_stub_in_lane as BodyEntry as usize
    }

    #[inline]
    pub fn scalar_stub() -> usize {
        scalar_entry_stub as ScalarEntry as usize
    }

    /// Writes the unpublished state: the stub entry and scalar entry, no rows or proofs, and no
    /// recovery space or body. A new cell and a withdrawn one are both in this state.
    pub fn unpublish(&self) {
        // The body the cell held no longer types its callers' calls (`LaneMethod::summary`).
        if self.body.get() != 0 {
            // SAFETY: a published cell's `body` is `Rc::as_ptr` of a body its view pins (`publish`), and the word is
            // zeroed when that body retires (`PublishedCode::retire`), so a nonzero word names a live body.
            unsafe { (*(self.body.get() as *const LaneMethod)).withdraw() }
        }
        self.entry.set(Self::stub());
        self.rows.set(0);
        self.proven.set(0);
        self.proven_entry.set(0);
        self.proven_body.set(0);
        self.scalar.set(Self::scalar_stub());
        self.proven_entry.set(0);
        self.proven_body.set(0);
        self.invalidation.set(0);
        self.recovery.set(std::ptr::addr_of!(NO_RECOVERY).addr());
        self.body.set(0);
        // The stub's entry reads the receiver from the header as any body without row entries does (`publish`).
        self.uses_this.set(1);
    }

    /// Publishes `method`'s entry and recovery space; it takes the cell back when it retires: the
    /// entry to the stub and the body word, which says whether the cell is published, to none.
    pub fn publish(&self, method: &PublishedLaneMethod) {
        let Some(body) = method.lease() else { return };
        self.recovery
            .set(std::ptr::addr_of!(body.recovery_space).addr());
        self.body.set(Rc::as_ptr(&body).addr());
        method.on_retire(&self.alive, &self.body, Rc::as_ptr(&body).addr(), 0);
        self.entry.set(body.entry_address());
        method.on_retire(&self.alive, &self.entry, body.entry_address(), Self::stub());
        self.invalidation.set(body.invalidation.address());
        self.rows.set(0);
        self.proven.set(0);
        self.numbers.set(0);
        // A body without row entries (a u-jit body) takes the receiver its caller writes, so a b-jit call row
        // writes it always: a b-jit caller of a body promoted to u-jit read a stale receiver otherwise.
        self.uses_this.set(1);
        if let Some(entries) = body.row_entries() {
            self.rows.set(entries.rows);
            method.on_retire(&self.alive, &self.rows, entries.rows, 0);
            self.proven.set(entries.proven);
            method.on_retire(&self.alive, &self.proven, entries.proven, 0);
            self.numbers.set(entries.numbers);
            self.uses_this.set(u64::from(entries.uses_this));
        }
        self.scalar.set(Self::scalar_stub());
        if let Some(scalar) = body.scalar_address() {
            self.scalar.set(scalar);
            method.on_retire(&self.alive, &self.scalar, scalar, Self::scalar_stub());
        }
        self.proven_entry.set(0);
        self.proven_body.set(0);
        if let Some(proven) = body.proven_address() {
            let owner = Rc::as_ptr(&body).addr();
            self.proven_body.set(owner);
            method.on_retire(&self.alive, &self.proven_body, owner, 0);
            self.proven_entry.set(proven);
            method.on_retire(&self.alive, &self.proven_entry, proven, 0);
        }
    }

    #[inline]
    pub fn withdraw(&self) {
        self.unpublish();
    }
}

/// A scalar entry: (context, numbers...) -> (status, result word), the status zero for a result.
pub type ScalarEntry = unsafe extern "C" fn(*mut CallContext) -> BodyReturn;

impl CallbackTrampoline {
    /// The callback's own call record and caller registers where `call`, a plain header's, is
    /// the trampoline's call record; `None` for any other plain activation.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn returns(&self, call: Ip) -> Option<(Ip, Registers)> {
        std::ptr::eq(call, self.records.as_ptr())
            .then(|| (self.call.get(), self.caller_registers.get()))
    }

    /// Whether `call`, a plain header's, is the array steps' call record: the header is an
    /// array step's callback, whose caller base word is its step's index (`LaneArrayStep`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn steps_return(&self, call: Ip) -> bool {
        std::ptr::eq(call, self.steps.as_ptr())
    }
}

/// The entry no body backs: it enters nothing. Its address is the cell's unpublished state
/// (`EntryCell::stub`), so it has exactly one instance: a tiny function is otherwise inlinable and
/// each codegen unit may get its own copy at its own address.
#[inline(never)]
pub unsafe extern "C" fn entry_stub_in_lane(
    _: *mut CallContext,
    _: u64,
    _: u64,
    _: *const u64,
) -> BodyReturn {
    BodyReturn {
        status: LANE_BODY_NOT_ENTERED,
        value: 0,
    }
}

/// The scalar entry no body backs: it enters nothing, so its caller restarts the call. One
/// instance, as `entry_stub_in_lane`.
#[inline(never)]
pub unsafe extern "C" fn scalar_entry_stub(_: *mut CallContext) -> BodyReturn {
    BodyReturn {
        status: LANE_BODY_NOT_ENTERED,
        value: 0,
    }
}

#[cfg(test)]
mod operand_tests {
    use super::*;

    #[test]
    fn feedback_never_drops_a_class_bit() {
        for bits in 0..=u16::MAX {
            let decoded = OperandKinds::from_fact(SiteFact::Operands(bits));
            assert_eq!(decoded.map(|kinds| u16::from(kinds.0)), (bits <= u16::from(u8::MAX)).then_some(bits));
        }
        assert_eq!(OperandKinds::from_fact(SiteFact::Decoded), Some(OperandKinds::NONE));
    }
}
