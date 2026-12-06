//! Activations and windows: a frame's activation record, its register window and how arguments fill it.

use super::*;

/// An environment activation's window past its registers (`activate_environment_in_lane`):
/// its environment, a pointer to the environment's slot storage (`WINDOW_SLOTS`), then its
/// `locals`; bit `k` of `captured` is set when local `k` lives in the environment
/// (`Function::local_slot_uses_environment`).
#[derive(Clone, Copy)]
pub struct EnvironmentWindow {
    pub locals: u16,
    pub captured: u64,
    /// Whether the function has a rest parameter (`Function::rest`).
    pub rest: bool,
    /// The local of a named function expression's own name (`Function::self_binding_slot`),
    /// which holds the callee.
    pub self_binding: Option<u16>,
    /// The leading parameters the compiler promoted in place (`Function::parameters_promoted_in_place`):
    /// parameter `k` below this lives in register `k`, which its call fills
    /// (`call_environment::EnvironmentPassed::in_registers`), and its local stays `undefined`.
    pub parameter_registers: u16,
    /// The `arguments` local (`Function::arguments_slot`) and whether the window answers its reads from the values
    /// it kept (`Function::reads_passed_arguments_only`, the local then holds `UNMATERIALIZED_ARGUMENTS`); else the
    /// entry binds the object made from every value passed.
    pub arguments: Option<(u16, bool)>,
}

/// The objects of one activation's `with` chain, kept inline up to the nesting a function usually has.
pub type WithChain = SmallVec<[Value; WITH_CHAIN_INLINE_OBJECTS]>;

pub const WITH_CHAIN_INLINE_OBJECTS: usize = 2;

/// The active frame's registers. Lane instructions never resize registers or
/// change the frame stack, so the base stays valid for the whole lane run.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Registers(pub *mut Value);

/// An environment window's entries after its registers: its environment, `DELETED` until
/// one is made (`window_environment`); the address of the environment's slot storage, which
/// never moves while it lives, held in a `Value`'s bits; the `EnvironmentWindow::captured`
/// mask, likewise; the words of the slot storage the window holds in place
/// (`staged::call_environment::lay_out_entries`) over its locals, which follow. Until a closure or a
/// frame needs the environment, every slot lives among the locals and the storage address
/// names that in-place storage, so a captured slot reads the same way before and after.
pub const WINDOW_ENVIRONMENT: u16 = 0;

pub const WINDOW_LOCALS: u16 = WINDOW_STORAGE + crate::heap::IN_PLACE_SLOTS_WORDS as u16;

pub const WINDOW_SLOTS: u16 = 1;

/// An activation a lane call made without a VM frame. Its registers are
/// a window of the lane stack; it returns to the record after `call` in its
/// caller, whose registers, view and memory it keeps for the return.
#[derive(Clone, Copy)]
#[repr(C, align(128))]
pub struct Activation {
    /// The frame prefix (`staged::frame`'s CALLEE, THIS, BODY, WINDOW words): the callee's
    /// descriptor, receiver, body and window, which emitted code writes for a direct call's frame
    /// (`ActivationKind::Native`) and which stays through its link (`NativeFrames`); only
    /// `window` for an activation the lane made. The callee is null for a frame the lane made.
    pub callee: *const DirectCallee,
    pub this: u64,
    pub body: usize,
    /// The address of its window of registers.
    pub window: usize,
    pub function: u32,
    pub call: Ip,
    pub caller_base: Ip,
    pub caller_registers: Registers,
    /// The program its caller runs, which its return makes the lane's again
    /// (`enter_program_in_lane`); its own is the next activation's caller program, or the
    /// lane's for the innermost.
    pub caller_program: ProgramId,
    pub kind: ActivationKind,
}

/// Where the kind's tag lies in an activation.
pub const KIND_OFFSET: usize = std::mem::offset_of!(Activation, kind);

/// The argument count of the pair copy in `copy_arguments`.
const PAIR_ARGUMENTS: u16 = 2;
/// The argument count of the triple copy in `copy_arguments`.
const TRIPLE_ARGUMENTS: u16 = PAIR_ARGUMENTS + 1;

/// Copies the `count` values at `source` to `destination`: a window of at most
/// `FIXED_ARGUMENT_COPIES` values as one move of its size, which needs no loop.
///
/// # Safety
/// Both ranges hold `count` values and do not overlap.
#[inline(always)]
pub unsafe fn copy_arguments(destination: *mut Value, source: *const Value, count: u16) {
    /// One move of `N` values.
    #[inline(always)]
    unsafe fn copy<const N: usize>(destination: *mut Value, source: *const Value) {
        // SAFETY: the caller's contract, for `N` values.
        unsafe {
            destination
                .cast::<[Value; N]>()
                .write_unaligned(source.cast::<[Value; N]>().read_unaligned())
        }
    }
    const _: () = assert!(FIXED_ARGUMENT_COPIES == TRIPLE_ARGUMENTS + 1);
    // SAFETY: the function's contract.
    unsafe {
        // Compares, not a table, so the common windows of a value or two take a branch each.
        if count <= PAIR_ARGUMENTS {
            if count == PAIR_ARGUMENTS {
                copy::<{ PAIR_ARGUMENTS as usize }>(destination, source);
            } else if count == 1 {
                copy::<1>(destination, source);
            }
        } else if count <= FIXED_ARGUMENT_COPIES {
            if count == FIXED_ARGUMENT_COPIES {
                copy::<{ FIXED_ARGUMENT_COPIES as usize }>(destination, source);
            } else {
                copy::<{ TRIPLE_ARGUMENTS as usize }>(destination, source);
            }
        } else {
            std::ptr::copy_nonoverlapping(source, destination, usize::from(count));
        }
    }
}

/// Initializes exactly the live register range. Admission may reserve a larger room,
/// but padding is not part of the activation's values or materialized frame.
///
/// # Safety
/// `registers` has writable storage for `count` values, none of them live.
#[inline(always)]
pub unsafe fn fill_window(registers: *mut Value, count: usize, initial: Value) {
    if count >= WINDOW_INLINE_FILL_LIMIT {
        for index in 0..count {
            // SAFETY: each destination lies within the caller's uninitialized range.
            unsafe { registers.add(index).write_unaligned(initial) };
        }
        return;
    }
    let mut tail = 0;
    if count >= WINDOW_FILL_BLOCK {
        // SAFETY: the logical range contains one complete block.
        unsafe {
            fill_half(registers, initial);
            fill_half(registers.add(WINDOW_FILL_HALF), initial);
        }
        tail = WINDOW_FILL_BLOCK;
    }
    if count & WINDOW_FILL_HALF != 0 {
        // SAFETY: this bit proves that a half block remains in the exact tail.
        unsafe { fill_half(registers.add(tail), initial) };
        tail += WINDOW_FILL_HALF;
    }
    if count & WINDOW_FILL_PAIR != 0 {
        // SAFETY: this bit proves that a pair remains after the half block.
        unsafe { fill_pair(registers.add(tail), initial) };
        tail += WINDOW_FILL_PAIR;
    }
    if !count.is_multiple_of(WINDOW_FILL_PAIR) {
        // SAFETY: the odd final value is within the logical range.
        unsafe { registers.add(tail).write_unaligned(initial) };
    }
}

/// Writes two values from `destination`, for `fill_window`.
#[inline(always)]
unsafe fn fill_pair(destination: *mut Value, initial: Value) {
    // SAFETY: the caller provides both uninitialized values. Individual stores
    // avoid aggregate-array temporaries in the production call handlers.
    unsafe {
        destination.write_unaligned(initial);
        destination.add(1).write_unaligned(initial);
    }
}

/// Writes a half block of values from `destination`, for `fill_window`.
#[inline(always)]
unsafe fn fill_half(destination: *mut Value, initial: Value) {
    // SAFETY: the caller provides a complete half block.
    unsafe {
        fill_pair(destination, initial);
        fill_pair(destination.add(WINDOW_FILL_PAIR), initial);
    }
}

/// What an activation keeps beyond its registers, by the kind of function it runs.
#[derive(Clone, Copy)]
#[repr(C, u8)]
pub enum ActivationKind {
    /// A native direct call's frame as emitted code wrote it: only the prefix words
    /// (`Activation::native`, the callee's descriptor, receiver, body and window) and this
    /// tag, no link state. `NativeFrames::link` makes it a `Script` activation when the lane
    /// first observes it; the prefix stays, as the descriptor of the frame above it.
    Native = KIND_NATIVE,
    Script(ScriptActivation) = KIND_SCRIPT,
    /// A Wasm activation keeps its caller's memory for the return and its requested
    /// register payload for guest-stack accounting, excluding admission padding. `program` is
    /// the function's own program, and `pc` the record its lane last left it at for a callout
    /// that may collect (`LaneStack::note_wasm_pc`): the collector reads its live registers
    /// there while no activation sits above it.
    Wasm {
        memory: MemoryView,
        frame_storage_bytes: usize,
        program: ProgramId,
        pc: u32,
    } = KIND_WASM,
    /// A Wasm activation a JavaScript call of an exported function made
    /// (`lane_wasm_export_frame`): it runs over `instance`, the export's instance environment
    /// (`LaneContext::instance`), and its return gives its caller, JavaScript, the result's
    /// JavaScript form (`CallCompletion::WasmExport`). The caller's receiver and environments
    /// stay in the context while it runs: no Wasm record reads or writes them.
    WasmEntry {
        instance: Value,
        result: Option<crate::WasmType>,
        frame_storage_bytes: usize,
        program: ProgramId,
        pc: u32,
    },
}

/// The values of a call window to copy as one fixed-size move each; a longer window copies
/// value by value.
pub const FIXED_ARGUMENT_COPIES: u16 = 4;

pub const WINDOW_FILL_BLOCK: usize = WINDOW_FILL_HALF * 2;

pub const WINDOW_FILL_HALF: usize = WINDOW_FILL_PAIR * 2;

pub const WINDOW_FILL_PAIR: usize = 2;

// Bound inline work to one complete block and its binary tail. Splitting longer
// ranges between inline stores and a library fill costs more than one direct fill.
pub const WINDOW_INLINE_FILL_LIMIT: usize = WINDOW_FILL_BLOCK * 2;

pub const WINDOW_STORAGE: u16 = 3;

/// The slot storage of environment `env`, which frame `frame` held when a lane local access
/// looked it up; null for none. A live environment's storage never moves, and no
/// collection runs in the lane, so it holds while that frame runs with that environment.
#[derive(Clone, Copy)]
pub struct FrameStorage {
    pub frame: usize,
    pub env: Value,
    pub slots: *mut crate::heap::EnvironmentSlots,
}

pub const KIND_SCRIPT: u8 = 1;

/// What a JavaScript activation's frame would hold beyond its registers
/// (`Vm::activate_plain_frame`), and the caller's lane state its return restores. Its own
/// receiver and environment live in the context while it runs (`LaneContext::this`, `env`)
/// and in the next script activation's caller state beneath that (`ActivationState::of`):
/// one fact, held once.
#[derive(Clone, Copy)]
pub struct ScriptActivation {
    pub callee: Value,
    /// Arguments passed, all in parameter registers.
    pub argc: u16,
    /// What its return yields to the call.
    pub completion: Completion,
    /// The `argc` values passed follow the registers in the window, for a forwarded
    /// `arguments` (`ScriptCallTarget::forwards`), for the construction a skipped
    /// forwarding constructor passed on (`Completion::Forwarder`), or for values passed past
    /// the parameters.
    pub forwards: bool,
    /// The register past its registers that holds the first value it kept (`forwards`), its
    /// function's register count, so a read of them looks up no function; 0 when it keeps none.
    pub kept: u16,
    /// Its environment and frame locals follow its registers (`CallEntry::Environment`).
    pub environment: bool,
    /// The record of the suspended frame a windowed activation runs over (`generator_windows`,
    /// `lane_roots`), which the lane's name lookups read the dynamic bindings of; null for any
    /// other activation.
    pub record: *mut crate::vm::activation::FrameRecord,
}

/// A fixed table of words, zero until written, in a mapping of its own: untouched zero pages, so it
/// costs memory only as far as it is ever written. A zeroed allocation below the allocator's
/// mapping threshold is written zero byte by byte on a worker thread's arena instead: the lane
/// stack's two 512 KiB tables were set and faulted at every VM's start.
pub struct ZeroedWords {
    base: std::ptr::NonNull<usize>,
    len: usize,
}

impl ZeroedWords {
    pub fn new(len: usize) -> Self {
        Self {
            base: super::site_table::storage::map_zeroed(len * size_of::<usize>()).cast(),
            len,
        }
    }
}

impl std::ops::Deref for ZeroedWords {
    type Target = [usize];
    #[inline(always)]
    fn deref(&self) -> &[usize] {
        // SAFETY: `base` maps `len` words, zero or written, which this table owns.
        unsafe { std::slice::from_raw_parts(self.base.as_ptr(), self.len) }
    }
}

impl std::ops::DerefMut for ZeroedWords {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [usize] {
        // SAFETY: as `deref`, borrowed uniquely.
        unsafe { std::slice::from_raw_parts_mut(self.base.as_ptr(), self.len) }
    }
}

impl Drop for ZeroedWords {
    fn drop(&mut self) {
        // SAFETY: the mapping `new` made, which nothing reads again.
        unsafe {
            super::site_table::storage::unmap(self.base.cast(), self.len * size_of::<usize>())
        };
    }
}

// SAFETY: the table owns its mapping as a `Vec` owns its buffer.
unsafe impl Send for ZeroedWords {}

impl Registers {
    #[inline(always)]
    pub fn get(self, register: u16) -> Value {
        // SAFETY: the view admits only register fields below
        // Function.registers, and frame setup sizes the register file to it.
        unsafe { *self.0.add(usize::from(register)) }
    }

    #[inline(always)]
    pub fn set(self, register: u16, value: Value) {
        // SAFETY: as for `get`; no reference into the register file is live.
        unsafe { *self.0.add(usize::from(register)) = value }
    }
}

/// One frame, as every reader and every return reads it (one-frame-one-call.md F4 (3),
/// Ledger (3)): the words every frame has (its native prefix, function, call record and caller
/// state), what kind it is, and what its side record carries. A plain header's are read from
/// its header words and side record (`LaneStack::plain_frame`), building no record; a record's
/// are its own (`ActivationView::of_record`). The walk (`frame_walk`), the pop
/// (`LaneStack::pop_activation`) and the innermost's read (`LaneStack::top_frame`) produce it,
/// and a frame that must become a record again (a spill, a materialization) is `record`. A
/// frame is a copy: writers edit it where it is.
#[derive(Clone, Copy)]
pub struct ActivationView {
    /// Its frame prefix: a record's own, a header's with no callee or body but its window.
    pub callee: *const DirectCallee,
    pub this: u64,
    pub body: usize,
    pub window: usize,
    pub function: u32,
    pub call: Ip,
    pub caller_base: Ip,
    pub caller_registers: Registers,
    pub caller_program: ProgramId,
    pub kind: ActivationKind,
    /// What its completion carries, from its side record (`SidePayload`).
    pub payload: SidePayload,
}

impl Registers {
    /// The frame's receiver, the context word just below register 0 (`FRAME_CONTEXT`): every
    /// register file (`RegisterFile`) and lane window (`LaneValues`) has it there.
    #[inline(always)]
    pub fn this(self) -> Value {
        // SAFETY: every frame's registers follow its context words.
        unsafe { *self.0.sub(CONTEXT_THIS) }
    }

    /// The frame's environment, the context word below its receiver: a lane activation's
    /// closure environment, `DELETED` for a VM frame, whose environment its frame holds.
    #[inline(always)]
    pub fn env(self) -> Value {
        // SAFETY: as for `this`.
        unsafe { *self.0.sub(CONTEXT_ENV) }
    }
}

impl ActivationView {
    /// The function it runs.
    #[inline(always)]
    pub fn function(&self) -> u32 {
        self.function
    }
    /// What kind of activation it is (a plain header is a `Script` activation that completes
    /// plainly, returns to a native through the callback trampoline, or steps an array
    /// iteration through the array steps' trampoline).
    #[inline(always)]
    pub fn kind(&self) -> ActivationKind {
        self.kind
    }
    /// Its prefix's WINDOW word, heap mark included (`Activation::window_word`).
    #[inline(always)]
    pub fn window_word(&self) -> usize {
        self.window
    }
    /// The address of its first register (`Activation::window_ptr`).
    #[inline(always)]
    pub fn window_ptr(&self) -> *mut Value {
        (self.window & !HEAP_WINDOW) as *mut Value
    }

    /// Its JavaScript frame state; `None` for Wasm and an unlinked native frame.
    #[inline(always)]
    pub fn script(&self) -> Option<ScriptActivation> {
        match self.kind {
            ActivationKind::Script(script) => Some(script),
            ActivationKind::Native
            | ActivationKind::Wasm { .. }
            | ActivationKind::WasmEntry { .. } => None,
        }
    }

    /// The pc of the call record it was entered from, in its caller's body; `None` for a native
    /// frame the lane has not linked, which keeps no link state.
    #[inline]
    pub fn caller_pc(&self) -> Option<usize> {
        // SAFETY: a linked activation's call record lies in its caller's body.
        (!matches!(self.kind, ActivationKind::Native))
            .then(|| unsafe { self.call.offset_from(self.caller_base) } as usize)
    }
}

impl ActivationView {
    /// The frame a record holds, with what its side record carries.
    #[inline(always)]
    pub fn of_record(record: &Activation, payload: SidePayload) -> Self {
        Self {
            callee: record.callee,
            this: record.this,
            body: record.body,
            window: record.window,
            function: record.function(),
            call: record.call(),
            caller_base: record.caller_base(),
            caller_registers: record.caller_registers(),
            caller_program: record.caller_program(),
            kind: *record.kind(),
            payload,
        }
    }
}

impl Activation {
    /// The function it runs.
    #[inline(always)]
    pub fn function(&self) -> u32 {
        self.function
    }
    /// The caller's records base, which its return makes the lane's again.
    #[inline(always)]
    pub fn caller_base(&self) -> Ip {
        self.caller_base
    }
    /// The caller's registers, which its return makes the lane's again.
    #[inline(always)]
    pub fn caller_registers(&self) -> Registers {
        self.caller_registers
    }
    /// The program its caller runs (`caller_program` field).
    #[inline(always)]
    pub fn caller_program(&self) -> ProgramId {
        self.caller_program
    }
    /// What kind of activation it is.
    #[inline(always)]
    pub fn kind(&self) -> &ActivationKind {
        &self.kind
    }

    /// The frame state of a JavaScript activation; `None` for Wasm and for a native frame
    /// the lane has not linked (`NativeFrames`), which no lane code observes.
    #[inline]
    pub fn script(&self) -> Option<&ScriptActivation> {
        match &self.kind {
            ActivationKind::Script(script) => Some(script),
            ActivationKind::Native
            | ActivationKind::Wasm { .. }
            | ActivationKind::WasmEntry { .. } => None,
        }
    }
}

impl ActivationView {
    /// The caller's registers.
    #[inline(always)]
    pub fn caller_registers(&self) -> Registers {
        self.caller_registers
    }
    /// The program its caller runs.
    #[inline(always)]
    pub fn caller_program(&self) -> ProgramId {
        self.caller_program
    }
}

impl Registers {
    /// The plain header's call record, caller registers and caller records.
    #[inline(always)]
    pub fn plain_caller(self) -> (Ip, Registers, Ip) {
        // SAFETY: the window's header was written at its push (`write_plain_header`).
        unsafe {
            (
                *self.0.sub(CONTEXT_CALL).cast::<Ip>(),
                *self.0.sub(CONTEXT_CALLER_REGISTERS).cast::<Registers>(),
                *self.0.sub(CONTEXT_CALLER_BASE).cast::<Ip>(),
            )
        }
    }
}

impl Activation {
    /// The caller's call record, which its return completes.
    #[inline(always)]
    pub fn call(&self) -> Ip {
        self.call
    }
}
