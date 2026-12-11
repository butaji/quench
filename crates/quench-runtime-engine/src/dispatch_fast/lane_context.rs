//! dispatch_fast: lane context.
#![allow(unused_imports)]
use super::*;

/// The hash multiplier of `row_shard`'s pick within a family's shards.
const SHARD_HASH_MULTIPLIER: u64 = 31;
/// The shard modules of each many-instance row handler (`generated_rows_*`, `sharded_handler!`): about 30 row
/// instances per codegen unit, as one unit's LLVM memory bounds how many units build at once.
pub(crate) const ROW_SHARDS: usize = 40;

/// Drops the storage pointers a lane context resolved before a collection, as
/// `after_nested_collection_in_lane` does after an in-place operation collected: the run's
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
        forget_environment_walks(&mut (*cx).walks);
        (*cx).walks.frame_storage = NO_FRAME_STORAGE;
        (*cx).walks.instance_slots = (Value::DELETED, std::ptr::null());
    }
}

/// Retires the thread's running lane context after a collection ran under it: a native call
/// out of the lane (`gc()`, a host callback) or an allocation that made one due. The run
/// continues past the call with nothing it resolved under the epoch before.
pub(crate) fn retire_running_lane_context() {
    let cx = tls_lane_context();
    if cx.is_null() {
        return;
    }
    // SAFETY: every active context has the repr(C) `LaneBinding` prefix, whose callback
    // owns its actual Host type.
    unsafe { (cx.cast::<LaneBinding>().as_ref().unwrap_unchecked().retire)(cx) };
}

pub(super) unsafe fn resume_lane_binding(context: *mut ()) {
    let cx = context.cast::<LaneContext>();
    // SAFETY: the prefix's callback was installed for this context's Host.
    let base = unsafe { vm(cx) }
        .heap_reads()
        .object_record_base()
        .unwrap_or(std::ptr::null());
    unsafe { (*cx).binding.object_base = base };
}

/// The storage of the running frame's captured environment (`LaneContext::frame_storage`),
/// for a frame run of a function other than the root whose frame holds one; `None` leaves
/// the access to the heap.
///
/// # Safety
/// Callers receive a raw pointer so no `&'static mut` aliases `vm(cx)`.
#[inline(always)]
pub(super) fn frame_storage_in_lane(
    cx: *mut LaneContext,
) -> Option<*mut quench_runtime::tier_surface::EnvironmentSlots> {
    let vm = unsafe { vm(cx) };
    let index = unsafe { (*cx).frame() };
    let frame = &vm.frames[index];
    if !frame.captured || frame.function == quench_runtime::vm::ROOT_FUNCTION_ID {
        return None;
    }
    let known = unsafe { (*cx).walks.frame_storage };
    let slots = if known.frame == index && known.env == frame.env {
        known.slots
    } else {
        find_frame_storage_in_lane(cx, index, frame.env)
    };
    (!slots.is_null()).then_some(slots)
}

/// `frame_storage_in_lane` past its cache: the environment's storage, recorded.
#[cold]
#[inline(never)]
pub(super) fn find_frame_storage_in_lane(
    cx: *mut LaneContext,
    frame: usize,
    env: Value,
) -> *mut quench_runtime::tier_surface::EnvironmentSlots {
    let vm = unsafe { vm(cx) };
    let slots = match vm.environment_mut(env) {
        Some(quench_runtime::tier_surface::EnvironmentRecord { slots, .. }) => {
            std::ptr::from_mut(slots)
        }
        _ => std::ptr::null_mut(),
    };
    unsafe { (*cx).walks.frame_storage = FrameStorage { frame, env, slots } };
    slots
}

/// The slots a `LaneContext::capture` reads, its tag cleared.
#[inline(always)]
pub(crate) fn capture_reads(capture: *const usize) -> *const usize {
    capture.map_addr(|address| address & !CAPTURE_STORES)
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
#[inline(always)]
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

/// The slots a `LaneContext::capture` tagged `CAPTURE_STORES` lets a store write.
#[inline(always)]
pub(crate) fn capture_stores(capture: *const usize) -> Option<*const usize> {
    (capture.addr() & CAPTURE_STORES != 0).then(|| capture_reads(capture))
}

/// The dense slot view of the environment a `LaneContext::capture` names (`None` where it has
/// none), and whether that capture admits direct stores (`capture_stores`).
///
/// # Safety
/// `capture` is null or names a live environment's storage, which the caller keeps live.
#[inline(always)]
pub(crate) unsafe fn capture_view(capture: *const usize) -> (Option<(*const Value, usize)>, bool) {
    // SAFETY: as the caller promises.
    (
        unsafe {
            quench_runtime::tier_surface::EnvironmentSlots::native_storage_view(capture_reads(
                capture,
            ))
        },
        capture_stores(capture).is_some(),
    )
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[inline(always)]
pub(super) fn tls_lane_context() -> *mut () {
    let value: *mut ();
    // SAFETY: the executable's own TLS block; local-exec offset fixed at link time.
    unsafe {
        std::arch::asm!("mov {}, qword ptr fs:[{}@TPOFF]", out(reg) value, sym LANE_CONTEXT, options(pure, nostack, readonly, preserves_flags))
    };
    value
}

#[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
#[inline(always)]
pub(super) fn tls_lane_context() -> *mut () {
    LANE_CONTEXT.0.get()
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[inline(always)]
pub(super) fn tls_lane_fuel() -> *mut u32 {
    let value: *mut u32;
    // SAFETY: as `tls_lane_context`.
    unsafe {
        std::arch::asm!("mov {}, qword ptr fs:[{}@TPOFF]", out(reg) value, sym LANE_FUEL, options(pure, nostack, readonly, preserves_flags))
    };
    value
}

#[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
#[inline(always)]
pub(super) fn tls_lane_fuel() -> *mut u32 {
    LANE_FUEL.0.get()
}

/// Spend one unit of the running lane's fuel; true when it was out, so the backward jump
/// takes `safepoint_at`. One decrement of a context field and one branch: the safepoint
/// test of every backward jump, in place of the stack-floor compare.
#[inline(always)]
pub(super) fn script_fuel_out(cx: *mut LaneContext) -> bool {
    // SAFETY: the run's context, which only this thread touches.
    unsafe {
        let (left, out) = (*cx).fuel.overflowing_sub(1);
        (*cx).fuel = left;
        out
    }
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[inline(always)]
pub(super) fn tls_lane_floor() -> *const std::sync::atomic::AtomicUsize {
    let value: *const std::sync::atomic::AtomicUsize;
    // SAFETY: as `tls_lane_context`.
    unsafe {
        std::arch::asm!("mov {}, qword ptr fs:[{}@TPOFF]", out(reg) value, sym LANE_FLOOR, options(pure, nostack, readonly, preserves_flags))
    };
    value
}

#[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
#[inline(always)]
pub(super) fn tls_lane_floor() -> *const std::sync::atomic::AtomicUsize {
    LANE_FLOOR.0.get()
}

/// The running lane's floor.
#[inline(always)]
pub(super) fn floor_in_lane() -> &'static std::sync::atomic::AtomicUsize {
    // SAFETY: set for the whole of a lane run to its VM's interrupt state, which the VM
    // holds; only read while a lane runs.
    unsafe { &*tls_lane_floor() }
}

/// The current stack address.
#[cfg(quench_lane_tail_calls)]
#[inline(always)]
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
#[inline(always)]
pub(super) fn stack_pointer() -> usize {
    COLLECTION_DUE_FLOOR - 1
}

/// `below_floor` of a JavaScript record, whose context register carries the run's floor
/// (`LaneContext::floor`) without the thread-local load.
#[inline(always)]
pub(super) fn script_below_floor(cx: *mut LaneContext) -> bool {
    // SAFETY: the run's floor cell, which its VM holds for the whole run.
    stack_pointer() < unsafe { &*(*cx).floor }.load(std::sync::atomic::Ordering::Relaxed)
}

/// After a lane allocation, a due collection raises the floor of the running lane, where
/// one runs: a linked region's general frame polls the heap's own counters instead.
#[inline(always)]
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
#[inline(always)]
pub(super) unsafe fn this_in_lane(cx: *mut LaneContext, r: Registers) -> Option<Value> {
    let this = r.this();
    if !this.is_deleted() {
        return Some(this);
    }
    unsafe { vm(cx).current_this((*cx).frame()) }
}

/// The running lane's context.
#[inline(always)]
pub(super) fn context_in_lane() -> *mut LaneContext {
    tls_lane_context().cast()
}

/// The general path executes the instruction at `ip`.
#[inline(always)]
pub(super) fn exit(ip: Ip) -> Ip {
    ip.map_addr(|address| address | EXIT_TAG)
}

/// The record a handler's result names, and whether the result leaves the lane there (`exit`).
#[inline(always)]
pub(super) fn exited(ip: Ip) -> (Ip, bool) {
    (
        ip.map_addr(|address| address & !EXIT_TAG),
        ip.addr() & EXIT_TAG != 0,
    )
}

/// SAFETY: the context outlives the lane run and no other reference to the
/// VM is live while a handler runs.
#[inline(always)]
pub(crate) unsafe fn vm<'a>(cx: *mut LaneContext) -> &'a mut Vm {
    unsafe { &mut *(*cx).vm }
}

/// The handler of the record at `ip`.
#[inline(always)]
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
#[inline(always)]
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

/// Each family's weight in the shard count beyond one shard per family (`row_shard`), from its rows' code size.
const SHARD_FAMILIES: [(ShardFamily, usize); 9] = [
    (ShardFamily::Numeric, 8),
    (ShardFamily::Names, 6),
    (ShardFamily::Property, 2),
    (ShardFamily::Keyed, 1),
    (ShardFamily::Literal, 1),
    (ShardFamily::Plain, 3),
    (ShardFamily::WasmInt, 5),
    (ShardFamily::WasmMemory, 4),
    (ShardFamily::WasmOther, 1),
];

const _: () = {
    let mut k = 0;
    while k < SHARD_FAMILIES.len() {
        assert!(SHARD_FAMILIES[k].0 as usize == k, "SHARD_FAMILIES lists the families in order");
        k += 1;
    }
};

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

/// The shard among `ROW_SHARDS` modules of a row instance over opcodes `ops` with const parameters `params`: each
/// family owns a run of shards (one, plus its weight's share of the shards past one per family), and the
/// parameters' hash picks one within it.
pub(crate) const fn row_shard(ops: &[u16], params: &[u64]) -> usize {
    let family = ops_family(ops) as usize;
    let mut total = 0;
    let mut k = 0;
    while k < SHARD_FAMILIES.len() {
        total += SHARD_FAMILIES[k].1;
        k += 1;
    }
    let spare = ROW_SHARDS - SHARD_FAMILIES.len();
    let mut weight = 0;
    k = 0;
    while k < family {
        weight += SHARD_FAMILIES[k].1;
        k += 1;
    }
    let start = family + weight * spare / total;
    let end = family + 1 + (weight + SHARD_FAMILIES[family].1) * spare / total;
    let mut hash = 0u64;
    let mut index = 0;
    while index < params.len() {
        hash = hash.wrapping_mul(SHARD_HASH_MULTIPLIER).wrapping_add(params[index]);
        index += 1;
    }
    start + (hash % (end - start) as u64) as usize
}

/// The value of register field `FIELD` of a record whose accumulator field
/// is `ACC`.
#[inline(always)]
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
        r.get(register)
    }
}

/// The record after `ip`.
#[inline(always)]
pub(super) fn following(ip: Ip) -> Ip {
    // SAFETY: validation ends every function in a terminator, so a lane
    // instruction that falls through has a successor.
    unsafe { ip.add(1) }
}
