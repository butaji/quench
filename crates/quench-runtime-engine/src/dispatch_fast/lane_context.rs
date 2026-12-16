//! dispatch_fast: lane context.
#![allow(unused_imports)]
pub(crate) use crate::compiled::lane_words::{vm, capture_reads, capture_stores, capture_view};
use quench_runtime::staged::Arenas;
use super::*;

/// The read stage of the running lane's VM (`Concrete::reading`): what a row that resolves an element,
/// extras or environment id reads its bases through.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn read_stage(cx: *mut LaneContext) -> Concrete<Arenas> {
    // SAFETY: `cx` is the running lane's context, and its VM is live for the lane's run.
    unsafe { vm(cx) }.heap_reads().reading_stage()
}

/// The hash multiplier of `row_shard`'s pick within a family's shards.
const SHARD_HASH_MULTIPLIER: u64 = 31;
/// Every pick has exactly one arm in every handler family. The array length
/// also checks the module count against the family boundaries at compile time.
macro_rules! shard_type {
    (@all [$($key:ident $generated:ident)*]) => {
        #[allow(non_camel_case_types)]
        #[derive(Clone, Copy)]
        pub(crate) enum RowShard { $($key),* }
        const ROW_SHARDS: [RowShard; FAMILY_RUNS[FAMILY_RUNS.len() - 1]] = [$(RowShard::$key),*];
    };
}
row_shards!(shard_type);

/// Drops the storage pointers a lane context resolved before a collection, as
/// the collector's retirement of the running context does after a collection: the run's
/// capture storage (whose `CAPTURE_STORES` tag let stores skip the barrier until the next
/// collection), its last outer capture walk, a frame's captured-locals storage and a Wasm
/// instance's slots. Each is found again by the path that found it first. The context's
/// stack is retired by the collector itself (`LaneStack::retire_after_collection`).
pub(super) unsafe fn retire_lane_binding(context: *mut ()) {
    let cx = context.cast::<LaneContext>();
    // SAFETY: the prefix's callback was installed for this context's Host; the context is
    // live while it is the thread's running or a suspended outer one.
    unsafe {
        (*cx).registers.set_capture(std::ptr::null());
        revoke_caller_capture_stores(&vm(cx).lane_stack);
        forget_environment_walks(&mut (*cx).walks);
        (*cx).walks.frame_storage = NO_FRAME_STORAGE;
        (*cx).walks.instance_slots = (Value::DELETED, std::ptr::null());
    }
}

/// Revokes the `CAPTURE_STORES` admission of every plain caller window under the running one: the
/// admission stood on the barrier its environment took once (`Vm::target_capture`), and a collection
/// marks that environment old again, so a caller's stores after its callee returns must take the
/// barrier anew (`admit_own_capture_stores`). The slots stay named: a live environment's run keeps its
/// address across collections, so only the tag is the fact the collection retires.
fn revoke_caller_capture_stores(stack: &LaneStack) {
    let mut window = Registers(stack.plain.registers.get());
    for _ in 0..stack.plain.depth.get() {
        // SAFETY: a plain header's caller registers word, written at its push.
        window = window.plain_caller().1;
        // The caller resumes with these words once its callee returns: the run's root activation last.
        window.set_capture(capture_reads(window.capture()));
    }
}

/// Retires the binding of the lane context `cx` when `collected` says a collection ran under it
/// (`retire_lane_binding`): the context resumes now, dropping what it resolved before. Null `cx`
/// is no context.
pub(crate) fn retire_binding(cx: *mut (), collected: bool) {
    if cx.is_null() || !collected {
        return;
    }
    // SAFETY: every active context is a `LaneContext`, whose binding is its retirement.
    unsafe { ((*cx.cast::<LaneContext>()).binding.retire)(cx) };
}

/// Retires the thread's running lane context after a collection ran under it: a native call
/// out of the lane (`gc()`, a host callback) or an allocation that made one due. The run
/// continues past the call with nothing it resolved under the epoch before.
pub(crate) fn retire_running_lane_context() {
    retire_binding(tls_lane_context(), true);
}

/// Whether the running frame of `function` keeps its local `slot` as the binding itself (any slot where
/// `None`): a function other than the root, or the root's own binding of `slot`
/// (`ResidualProgram::root_slot_is_own_binding`), which no global or import rule reads past.
///
/// # Safety
/// `cx` is the running lane's context.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn frame_binds_slot(
    cx: *mut LaneContext,
    function: u32,
    slot: Option<u16>,
) -> bool {
    function != quench_runtime::vm::ROOT_FUNCTION_ID
        || slot
            .is_some_and(|slot| unsafe { &*(*cx).code }.root_slot_is_own_binding(usize::from(slot)))
}

/// A captured frame's slot storage and the identities used to interpret its slots.
/// Copy the identities before a storage miss borrows the VM again.
pub(super) struct CapturedSlots {
    pub(super) storage: std::ptr::NonNull<usize>,
    pub(super) env: Value,
    pub(super) function: u32,
}

/// The running frame's storage where it binds `slot` (`frame_binds_slot`).
/// The pointer is valid during the lane run, which cannot collect.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn frame_storage_in_lane(
    cx: *mut LaneContext,
    slot: Option<u16>,
) -> Option<CapturedSlots> {
    let vm = unsafe { vm(cx) };
    let index = unsafe { (*cx).frame() };
    let frame = &vm.frames[index];
    if !frame.captured || !unsafe { frame_binds_slot(cx, frame.function, slot) } {
        return None;
    }
    let (env, function) = (frame.env, frame.function);
    let known = unsafe { (*cx).walks.frame_storage };
    let slots = if known.frame == index && known.env == env {
        known.slots
    } else {
        find_frame_storage_in_lane(cx, index, env)
    };
    Some(CapturedSlots {
        storage: std::ptr::NonNull::new(slots)?,
        env,
        function,
    })
}

/// `frame_storage_in_lane` past its cache: the environment's storage, recorded.
#[cold]
#[inline(never)]
pub(super) fn find_frame_storage_in_lane(
    cx: *mut LaneContext,
    frame: usize,
    env: Value,
) -> *mut usize {
    let vm = unsafe { vm(cx) };
    let slots = vm
        .heap_reads()
        .environment_storage(env)
        .map_or(std::ptr::null_mut(), |storage| storage.cast_mut());
    unsafe { (*cx).walks.frame_storage = FrameStorage { frame, env, slots } };
    slots
}


/// The local slots (address and count) of the VM frame the lane context `cx` runs, as the lane's handlers read
/// them (`lane_frame::staged_load_local_plain`); none where there is no context (a test's entry).
///
/// # Safety
/// `cx` is null or a live `LaneContext`.
pub(super) unsafe fn frame_locals(cx: *mut ()) -> (*mut Value, usize) {
    std::ptr::NonNull::new(cx.cast::<LaneContext>()).map_or((std::ptr::null_mut(), 0), |cx| {
        // SAFETY: the caller's contract; the VM and its frame outlive the lane run.
        let (frames, root) = unsafe { (&mut vm(cx.as_ptr()).frames, (*cx.as_ptr()).root) };
        // A job's activations run in no frame (`LaneRoot::Job`).
        root.frame().map_or((std::ptr::null_mut(), 0), |frame| {
            (
                frames[frame].locals.as_mut_ptr(),
                frames[frame].locals.len(),
            )
        })
    })
}

/// The frame slot `local` a numeric local target writes (`WideInstruction::numeric_local_target`), as the
/// VM's completion writes it (`Vm::run_row_completed`, the frame's own locals): in a frame run only (its
/// registers hold the deleted environment marker), not a root body's. `None` elsewhere: a frameless
/// activation's slot is the general step's.
///
/// # Safety
/// `cx` is the running lane's context.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn numeric_local_slot(cx: *mut LaneContext, local: u16) -> Option<*mut Value> {
    if !unsafe { (*cx).registers }.env().is_deleted() {
        return None;
    }
    let vm = unsafe { vm(cx) };
    let frame = &mut vm.frames[unsafe { (*cx).frame() }];
    if frame.function == ROOT_FUNCTION_ID {
        return None;
    }
    frame
        .locals
        .get_mut(usize::from(local))
        .map(std::ptr::from_mut)
}



/// One thread-local lane slot read: a `fs:`-relative load of the executable's own TLS block on
/// x86_64 Linux (local-exec offset fixed at link time), the `thread_local!` read elsewhere.
macro_rules! tls_slot {
    ($name:ident, $slot:ident, $ty:ty) => {
        #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        pub(super) fn $name() -> $ty {
            let value: $ty;
            // SAFETY: the executable's own TLS block; local-exec offset fixed at link time.
            unsafe {
                std::arch::asm!("mov {}, qword ptr fs:[{}@TPOFF]", out(reg) value, sym $slot, options(pure, nostack, readonly, preserves_flags))
            };
            value
        }

        #[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        pub(super) fn $name() -> $ty {
            $slot.with(std::cell::Cell::get)
        }
    };
}

tls_slot!(tls_lane_context, LANE_CONTEXT, *mut ());
tls_slot!(tls_lane_fuel, LANE_FUEL, *mut u32);
tls_slot!(tls_lane_floor, LANE_FLOOR, *const std::sync::atomic::AtomicUsize);

/// Spend one unit of the running lane's fuel; true when it was out, so a backward jump
/// takes `safepoint_at`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn script_fuel_out(cx: *mut LaneContext) -> bool {
    // SAFETY: the run's context, which only this thread touches.
    unsafe {
        let (left, out) = (*cx).fuel.overflowing_sub(1);
        (*cx).fuel = left;
        out
    }
}

/// The running lane's floor.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn floor_in_lane() -> &'static std::sync::atomic::AtomicUsize {
    // SAFETY: set for the whole of a lane run to its VM's interrupt state, which the VM
    // holds; only read while a lane runs.
    unsafe { &*tls_lane_floor() }
}

/// The current stack address.
#[cfg(quench_lane_tail_calls)]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn stack_pointer() -> usize {
    let sp: usize;
    // SAFETY: reads the stack pointer register; no memory, stack or flags.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!("mov {}, rsp", out(reg) sp, options(nomem, nostack, preserves_flags));
    }
    // SAFETY: as above.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        std::arch::asm!("mov {}, sp", out(reg) sp, options(nomem, nostack, preserves_flags));
    }
    sp
}

/// Without sibling calls every handler returns to the lane loop, so a run's
/// stack cannot grow; this address lies above every stack floor and below
/// the due-collection floor.
#[cfg(not(quench_lane_tail_calls))]
#[inline]
pub(super) fn stack_pointer() -> usize {
    COLLECTION_DUE_FLOOR - 1
}

/// `below_floor` of a JavaScript record, whose context register carries the run's floor
/// (`LaneContext::floor`) without the thread-local load.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn script_below_floor(cx: *mut LaneContext) -> bool {
    // SAFETY: the run's floor cell, which its VM holds for the whole run.
    stack_pointer() < unsafe { &*(*cx).floor }.load(std::sync::atomic::Ordering::Relaxed)
}

/// After a lane allocation, a due collection raises the floor of the running lane, where
/// one runs: a linked region's general frame polls the heap's own counters instead.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn note_allocation(vm: &Vm) {
    if vm.collection_due() {
        raise_collection_floor(vm);
    }
}

/// `note_allocation` of a due collection, out of line: the floor raised, the fuel spent and the
/// activation limit closed, so the lane stops at its next poll.
#[cold]
#[inline(never)]
fn raise_collection_floor(vm: &Vm) {
    let floor = tls_lane_floor();
    // SAFETY: as `lane_floor`, while a lane runs; null otherwise.
    if let Some(floor) = unsafe { floor.as_ref() } {
        floor.store(COLLECTION_DUE_FLOOR, std::sync::atomic::Ordering::Relaxed);
    }
    // SAFETY: as `fuel_out`, while a lane runs; null otherwise.
    if let Some(fuel) = unsafe { tls_lane_fuel().as_mut() } {
        *fuel = 0;
    }
    vm.lane_stack.activation_limit.set(0);
    // The proved calls' bound on the plain depth (`PlainFrames::bound`) follows the limit.
    vm.lane_stack.plain.bound.set(0);
}

/// The running activation's `this`; `None` where the general path decides it (a
/// derived constructor before `super()`).
///
/// # Safety
/// `cx` is the running lane's context.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn this_in_lane(cx: *mut LaneContext, r: Registers) -> Option<Value> {
    let this = r.this();
    if !this.is_deleted() {
        return Some(this);
    }
    unsafe { vm(cx).current_this((*cx).frame()) }
}

/// The running lane's context.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn context_in_lane() -> *mut LaneContext {
    tls_lane_context().cast()
}

/// The handler's result that leaves the lane by `at` (`LaneExit::At`): the exit is stored in the running
/// lane's context, which `exited` reads, and the result is the marker `EXIT_TAG` tags. The general path
/// executes the record `at` names. A marker is consumed before another exit is made.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn exit(cx: *mut LaneContext, at: crate::compiled::LaneExit) -> Ip {
    // SAFETY: the running lane's context.
    unsafe { (*cx).exit = at };
    std::ptr::without_provenance(EXIT_TAG)
}

/// The record a handler's result names, and whether the result leaves the lane there (`exit`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn exited(cx: *mut LaneContext, next: Ip) -> (Ip, bool) {
    if next.addr() & EXIT_TAG == 0 {
        return (next, false);
    }
    // SAFETY: the running lane's context; the marker's exit is the one stored last.
    let crate::compiled::LaneExit::At(at) = (unsafe { (*cx).exit }) else {
        unreachable!("a lane exit names its record")
    };
    (std::ptr::with_exposed_provenance(at), true)
}


/// The handler of the record at `ip`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn handler(ip: Ip) -> Handler {
    // SAFETY: a view is only run by the VM type whose handlers built it, and
    // every reachable record is initialized.
    unsafe { std::mem::transmute::<*const (), Handler>((*ip).handler()) }
}

/// The lane context record `OP`'s row runs in: the view's bytes, which `MemoryView::script` makes
/// that context, for a JavaScript record; the thread's for a record a Wasm view may dispatch, whose
/// bytes are its linear memory and carry no context: a Wasm op (`Traits::WASM_OPCODE`) or a
/// JavaScript op Wasm lowering also emits (`Traits::WASM_LOWERED`, such as `br`'s `Jump`). A
/// JavaScript view's bytes are the assertion.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn row_context<const OP: u16>(view: *mut LaneContext) -> *mut LaneContext {
    use quench_runtime::bytecode::Traits;
    if const {
        matches!(Op::from_index(OP as usize), Some(op) if op.traits().has(Traits::WASM_OPCODE.union(Traits::WASM_LOWERED)))
    } {
        context_in_lane()
    } else {
        debug_assert_eq!(
            view,
            context_in_lane(),
            "a JavaScript view carries its context"
        );
        view
    }
}

/// The shard families of a row: the rows one staged step family reaches (`staged::row_step`), so an edit to one
/// family's rows recompiles only the codegen units of that family's shards. Rustc keeps every instance of a
/// handler in its module's unit, and each instance inlines its family's step whole (its operation is matched at
/// run time), so a family spread over every shard made an edit to one row recompile all of them.
#[derive(Clone, Copy)]
enum ShardFamily {
    /// The Number step: Number, Arith and Generic rows, whose comparisons and keys convert numbers.
    Numeric,
    /// The environment, global, capture and iteration rows, and the activation entries.
    Names,
    /// Named property reads and writes.
    Property,
    /// Deletes and element accesses.
    Keyed,
    /// Literal allocations.
    Literal,
    /// Jumps, moves, locals, `this` and the rows of the whole `step` (`RowStep::Full`).
    Plain,
    /// The Wasm integer operators and jumps.
    WasmInt,
    /// The Wasm direct memory accesses.
    WasmMemory,
    /// The other Wasm rows: floats, instance state, vectors.
    WasmOther,
}

/// Where each family's run of shards starts, in `ShardFamily` order, and the end of the last: a family's run is
/// sized by its rows' code size (Numeric 9, Names 7, Property 3, Keyed 2, Literal 2, Plain 4, WasmInt 6,
/// WasmMemory 5, WasmOther 2).
const FAMILY_RUNS: [usize; 10] = [0, 9, 16, 19, 21, 23, 27, 33, 38, 40];

/// The shard family of opcode `op`'s row.
const fn shard_family(op: quench_runtime::bytecode::Op) -> ShardFamily {
    use quench_runtime::staged::RowStep as R;
    match quench_runtime::staged::row_step(op) {
        R::Number | R::Arith | R::Generic => ShardFamily::Numeric,
        R::Names | R::Entry => ShardFamily::Names,
        R::Property => ShardFamily::Property,
        R::Keyed => ShardFamily::Keyed,
        R::Literal => ShardFamily::Literal,
        R::Flow | R::Local | R::Value | R::Full => ShardFamily::Plain,
        R::WasmInt | R::WasmJump => ShardFamily::WasmInt,
        R::WasmMemory => ShardFamily::WasmMemory,
        R::WasmFloat | R::WasmState | R::WasmVector => ShardFamily::WasmOther,
    }
}

/// The family of a row over opcodes `ops` (a fused pair's or chain's links): the Number step where any link runs it,
/// else the first link's that is no plain move or jump, else `Plain`. A chain's absent link (`staged::NO_LINK`) names
/// no opcode.
const fn ops_family(ops: &[u16]) -> ShardFamily {
    let mut family = ShardFamily::Plain;
    let mut index = ops.len();
    while index > 0 {
        index -= 1;
        if let Some(op) = quench_runtime::bytecode::Op::from_index(ops[index] as usize) {
            match shard_family(op) {
                ShardFamily::Numeric => return ShardFamily::Numeric,
                ShardFamily::Plain => {}
                other => family = other,
            }
        }
    }
    family
}

/// The shard among `ROW_SHARDS` modules of a row instance over opcodes `ops` with const parameters `params`: the
/// parameters' hash picks one within the run of its family (`FAMILY_RUNS`).
pub(crate) const fn row_shard(ops: &[u16], params: &[u64]) -> RowShard {
    let family = ops_family(ops) as usize;
    let (start, end) = (FAMILY_RUNS[family], FAMILY_RUNS[family + 1]);
    let mut hash = 0u64;
    let mut index = 0;
    while index < params.len() {
        hash = hash.wrapping_mul(SHARD_HASH_MULTIPLIER).wrapping_add(params[index]);
        index += 1;
    }
    ROW_SHARDS[start + (hash % (end - start) as u64) as usize]
}

/// The value of register field `FIELD` of a record whose accumulator field
/// is `ACC`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn read<const ACC: u8, const FIELD: u8>(
    r: Registers,
    register: u16,
    view: Carried,
) -> Value {
    if ACC == FIELD {
        // SAFETY: the view selects an accumulator-reading record only after the producer
        // that set it.
        unsafe { view.acc.get() }
    } else {
        r.get(Register::from_raw(register))
    }
}

/// The record after `ip`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn following(ip: Ip) -> Ip {
    // SAFETY: validation ends every function in a terminator, so a lane
    // instruction that falls through has a successor.
    unsafe { ip.add(1) }
}
