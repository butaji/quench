//! Proved loop kernels: a counted loop whose body is straight-line Number work over record
//! arrays runs as one record (`loop_kernel_head`, on the loop's test record) that executes
//! the body column-wise over chunks of iterations in Rust loops, instead of one dispatched
//! record per operation per iteration.
//!
//! A kernel is the loop's own semantics with every per-iteration check moved to the loop's
//! entry or to the end of a chunk (`shape` finds the loops, `run` executes them):
//! - the loop is `H: JumpBinaryFalse counter REL bound -> exit; body; Jump H`, the exit right
//!   after the jump, and the body straight-line `GetIndex`, `SetIndex`, Number operators,
//!   `IncDec`, `Move` and `LoadConst`;
//! - every register the body writes is an induction (stepped by a constant, an int32 at
//!   entry) or a value the body computes; every index is an induction or an unwritten
//!   register plus a constant; every base is an unwritten register holding a record array;
//! - so the trip count comes from the test, the bounds of every access are checked once for
//!   the whole run, and each operator's operands are Numbers (loaded elements are checked as
//!   they are decoded), which makes every operator its f64 or int32 operation, exactly.
//!
//! The body's operations form a dataflow graph. Operations that do not depend on a value the
//! previous iteration computed (a recurrence, such as `s += ...`) run column-wise over a
//! chunk, each a tight loop the compiler vectorizes; the rest run in one scalar pass over the
//! chunk in body order. A chunk commits its stores only after every element it read was a
//! Number and every element it replaces was present; otherwise it is discarded, the
//! registers are written as the previous chunk left them, the loop's own records run from
//! there, and the kernel stands down for the rest of the view's life. A store and a load of
//! the same array are ordered by their index distance, fixed at entry: a load reaching an
//! element an earlier iteration of the same chunk stores shortens the chunk below that
//! distance. Chunks also end at the run's safepoint (`script_below_floor`).
use super::*;
use quench_runtime::bitset::BitSet;
use quench_runtime::staged::meaning_facts as facts;

pub(crate) mod machine;
pub(crate) mod recur;
pub(crate) mod run;
pub(crate) mod shape;
pub(crate) mod typed;

use recur::Recurrence;
use run::State;
pub(crate) use shape::Shape;

/// Live kernels by slot: a kernel's test record names its slot in `call_link`, which a test
/// record holds no call link in.
#[thread_local]
static KERNELS: std::cell::UnsafeCell<Vec<*const LoopKernel>> =
    std::cell::UnsafeCell::new(Vec::new());

/// The registry shrinks once its capacity exceeds this many times its slots in use...
const REGISTRY_SHRINK_FACTOR: usize = 4;
/// ...counting at least this many slots.
const REGISTRY_MIN_SLOTS: usize = 8;

use crate::compiled::tier_policy::KERNEL_SHORT_DECLINES;
/// Maximum decline credits accumulated by successful kernel runs (keeps memory bounded while
/// protecting triangular/variable-trip loops from standing down on short tail iterations).
const MAX_KERNEL_CREDITS: u32 = 1 << 20;
/// A loop's kernel: its shape, the test record's own handler, and its run state.
pub(crate) struct LoopKernel {
    pub shape: Shape,
    pub recurrence: Recurrence,
    pub slot: u16,
    /// The test record's handler before the kernel took it, which runs where the kernel runs
    /// nothing.
    pub original: std::cell::Cell<LaneRow>,
    pub declines: std::cell::Cell<u32>,
    pub credits: std::cell::Cell<u32>,
    /// The loop's parked site (`install_loop_sites`), null where it has none or the kernel stood
    /// down: the kernel places it at the loop's jump where it stands down (`stand_down`).
    pub parked: std::cell::Cell<*const LoopSite>,
    /// The run's columns (`run`), kept between runs.
    pub scratch: std::cell::UnsafeCell<Vec<f64>>,
    /// The run's entry facts and recurrences (`State`), kept between runs: an entry
    /// writes the slots its shape uses and copies nothing. Made by the first run (`LoopKernel::run`):
    /// a kernel that never runs keeps none of its roughly 2 KB.
    pub state: std::cell::UnsafeCell<Option<Box<State>>>,
}

/// The recurrence pass that runs the loop of `shape`: `Machine` (interpreted scalar pass) is
/// admitted only when JIT tiers do not run (`allow_machine`).
fn pass(shape: &Shape, allow_machine: bool) -> Option<recur::Recurrence> {
    recur::Recurrence::of(shape).filter(|recurrence| allow_machine || !recurrence.interprets())
}

/// Drops the temps (registers the body writes before it reads them) dead where the loop exits:
/// an expression's scratch registers, whose last values no one reads, so the run neither keeps
/// their columns nor writes their final values. The loop's one exit is its test's jump past
/// the backedge; a register the masks do not cover stays.
/// `false` where a register the body writes under a branch only (`Shape::guarded`) may be live
/// past the loop, or no masks say: such a loop has no kernel.
fn drop_dead_temps(
    shape: &mut Shape,
    decoded: &[WideInstruction],
    header: usize,
    backedge: usize,
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
) -> bool {
    let guarded = shape.guarded.is_empty();
    let Some(masks) = live else { return guarded };
    let Some(width) = super::int_kinds::covered(masks) else { return guarded };
    let Some(exit) = loop_exit(decoded, header, backedge, shape.header_guard.is_some()) else {
        return guarded;
    };
    let Some(after) = (exit == backedge + 1).then(|| masks.get(exit)).flatten() else {
        return guarded;
    };
    let check_head = !shape.bailouts.is_empty() || shape.header_guard.is_some();
    let head_mask = if check_head {
        let Some(m) = masks.get(header) else { return false };
        Some(m)
    } else {
        None
    };
    let live = |reg: u16| {
        let i = usize::from(reg);
        i >= width || after.contains(i) || head_mask.is_some_and(|m| m.contains(i))
    };
    shape.temps.retain(|&(reg, _)| live(reg));
    !shape.guarded.iter().any(|&reg| live(reg))
}

/// The target of the loop's counted compare-and-jump in `header..=backedge`: the loop's exit.
fn loop_exit(
    decoded: &[WideInstruction],
    header: usize,
    backedge: usize,
    has_header_guard: bool,
) -> Option<usize> {
    let start = if has_header_guard { header + 1 } else { header };
    (start..=backedge)
        .find(|&pc| facts::is_compare_jump(decoded[pc]))
        .map(|pc| decoded[pc].jump_target() as usize)
}

/// A register scalar of `shape` that every definition in the function loads with a non-number
/// constant (`a === "abc"` in the body): the kernel runs on numbers, so every entry would decline,
/// and an installed kernel costs the view its int kinds and proven loop step (`int_kinds`).
fn never_number_scalar(
    shape: &Shape,
    decoded: &[WideInstruction],
    constants: &[Value],
) -> Option<u16> {
    use quench_runtime::compile::liveness::{RegisterSet, definitions, register_in};
    shape.scalars.iter().find_map(|scalar| {
        let shape::Scalar::Register(register) = *scalar else {
            return None;
        };
        if usize::from(register) >= RegisterSet::BITS as usize {
            return None;
        }
        let mut defined = false;
        for &instruction in decoded {
            if !register_in(definitions(instruction, &[]), usize::from(register)) {
                continue;
            }
            let non_number =
                quench_runtime::staged::meaning_residual::is_load_const_opcode(instruction)
                    && instruction.result_flags() == 0
                    && constants
                        .get(instruction.constant_index())
                        .is_some_and(|constant| constant.as_number().is_none());
            if !non_number {
                return None;
            }
            defined = true;
        }
        defined.then_some(register)
    })
}

#[quench_macros::ext(LoopKernelOps1)]
impl LoopKernel {
    /// The recurrence of the loop `header..=backedge`'s kernel, where it has one: the tiers leave
    /// such a loop to it, as their rows run it slower (`install_loop_sites`, `base_region::kernel_entries`).
    pub(crate) fn recurrence(
        decoded: &[WideInstruction],
        constants: &[Value],
        function: &Function,
        span: (usize, usize),
        live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    ) -> Option<recur::Recurrence> {
        Self::shaped(decoded, constants, function, span, live, false)
            .map(|(_, recurrence)| recurrence)
    }
    fn shaped(
        decoded: &[WideInstruction],
        constants: &[Value],
        function: &Function,
        (header, backedge): (usize, usize),
        live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
        allow_machine: bool,
    ) -> Option<(Shape, recur::Recurrence)> {
        let try_shape = |allow_bailouts| {
            let mut shape = Shape::of(
                decoded,
                constants,
                usize::from(function.registers),
                header,
                backedge,
                allow_bailouts,
            )?;
            (drop_dead_temps(&mut shape, decoded, header, backedge, live)
                && never_number_scalar(&shape, decoded, constants).is_none())
            .then(|| pass(&shape, allow_machine).map(|recurrence| (shape, recurrence)))
            .flatten()
        };
        try_shape(false).or_else(|| try_shape(true))
    }
    /// Whether the kernel runs the loop in fewer instructions than a tier's rows (`Recurrence::beats_rows`); a word fold over a non-integer constant (`k * 0.5`) declines its every chunk.
    pub(crate) fn beats_rows(
        decoded: &[WideInstruction],
        constants: &[Value],
        function: &Function,
        span: (usize, usize),
        live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    ) -> bool {
        Self::shaped(decoded, constants, function, span, live, false).is_some_and(|(shape, recurrence)| recurrence.beats_rows() && !(recurrence.word_fold() && shape.scalars.iter().any(|scalar| matches!(scalar, shape::Scalar::Const(constant) if constant.fract() != 0.0))))
    }

    /// The registered kernel of the loop `header..=backedge`, if it has one.
    fn of(
        decoded: &[WideInstruction],
        constants: &[Value],
        function: &Function,
        (header, backedge): (usize, usize),
        original: LaneRow,
        live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
        allow_machine: bool,
    ) -> Option<Box<Self>> {
        // The tiers judge the same shape and pass (`shaped`, `beats_rows`).
        let (shape, recurrence) =
            Self::shaped(decoded, constants, function, (header, backedge), live, allow_machine)?;
        let mut kernel = Box::new(LoopKernel {
            shape,
            recurrence,
            slot: NO_CALL_LINK,
            original: std::cell::Cell::new(original),
            declines: std::cell::Cell::new(0),
            credits: std::cell::Cell::new(0),
            parked: std::cell::Cell::new(std::ptr::null()),
            scratch: std::cell::UnsafeCell::new(Vec::new()),
            state: std::cell::UnsafeCell::new(None),
        });
        kernel.slot = register(&kernel)?;
        Some(kernel)
    }

    pub(super) fn note_decline(&self) {
        let credits = self.credits.get();
        if credits > 0 {
            self.credits.set(credits - 1);
        } else {
            self.declines.set(self.declines.get().saturating_add(1));
        }
    }

    fn original(&self) -> Handler {
        self.original.get().dispatch()
    }

    /// Gives the head record at `ip` back its own row for good, and the loop's jump its parked
    /// site, if it has one: the tiers take the loop from here on.
    fn stand_down(&self, base: Ip, ip: Ip) {
        // SAFETY: as `requicken_at`; the record holds this kernel, in the view `base` starts.
        unsafe { set_record_row(base, ip, self.original.get()) };
        let site = self.parked.replace(std::ptr::null());
        if !site.is_null() {
            // SAFETY: the site is its view's (`install_loop_kernels`), which outlives the kernel, and
            // `ip` is its loop's header record.
            unsafe { super::loop_site_installation::unpark_loop_site(&*ip, &*site) };
        }
    }
}

/// Registers `kernel`, whose box keeps its address, in a free slot.
fn register(kernel: &LoopKernel) -> Option<u16> {
    // SAFETY: the registry is this thread's; no reference into it is held.
    let kernels = unsafe { &mut *KERNELS.get() };
    let slot = kernels
        .iter()
        .position(|entry| entry.is_null())
        .unwrap_or_else(|| {
            kernels.push(std::ptr::null());
            kernels.len() - 1
        });
    let slot = u16::try_from(slot)
        .ok()
        .filter(|&slot| slot < NO_CALL_LINK)?;
    kernels[usize::from(slot)] = kernel;
    Some(slot)
}

/// Gives each loop that has a kernel its kernel record (`loop_kernel_head`) on the loop's test
/// record, and the kernel the loop's parked site (`install_loop_sites`), which it places where it
/// stands down; a parked site no kernel takes is placed here. Runs after every other pass: the
/// kernel keeps the record's final handler and leaves the record's operand to it.
pub(crate) fn install_loop_kernels(
    decoded: &[WideInstruction],
    constants: &[Value],
    function: &Function,
    exits: &BitSet,
    (records, loops): (&mut [RecordDraft], &[LoopSite]),
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    allow_machine: bool,
) -> Box<[Box<LoopKernel>]> {
    let mut kernels = Vec::new();
    for backedge in 0..decoded.len() {
        let Some(header) = kernel_header(decoded, exits, records, backedge) else {
            continue;
        };
        let Some(kernel) = LoopKernel::of(
            decoded,
            constants,
            function,
            (header, backedge),
            records[header].row(),
            live,
            allow_machine,
        ) else {
            continue;
        };
        records[header].set_row(lane_row!(loop_kernel_head));
        records[header].call_link.set(kernel.slot);
        kernel.parked.set(parked_site(loops, backedge));
        kernels.push(kernel);
    }
    place_unkerneled_sites(records, loops, &kernels);
    kernels.into_boxed_slice()
}

/// The header of the loop closed at `backedge`, where that record is a jump backward to a header
/// that is no loop exit and holds no kernel yet.
fn kernel_header(
    decoded: &[WideInstruction],
    exits: &BitSet,
    records: &[RecordDraft],
    backedge: usize,
) -> Option<usize> {
    let jump = decoded[backedge];
    if !facts::is_jump_operation(crate::compiled::decoded(jump).as_ref()) {
        return None;
    }
    let header = jump.jump_target() as usize;
    (header < backedge
        && !exits.contains(header)
        && records[header].call_link.get() == NO_CALL_LINK)
        .then_some(header)
}

/// The parked site of the loop closed at `backedge` (`loop_site_installation::site_parked`), null where
/// it has none.
fn parked_site(loops: &[LoopSite], backedge: usize) -> *const LoopSite {
    loops
        .iter()
        .find(|site| {
            site.backedge as usize == backedge && super::loop_site_installation::site_parked(site)
        })
        .map_or(std::ptr::null(), std::ptr::from_ref)
}

/// Unparks each parked site no kernel holds (`install_loop_sites`): no kernel took its loop, so the
/// tiers take it from the start.
fn place_unkerneled_sites(
    records: &[RecordDraft],
    loops: &[LoopSite],
    kernels: &[Box<LoopKernel>],
) {
    for site in loops {
        let held = kernels
            .iter()
            .any(|kernel| std::ptr::eq(kernel.parked.get(), site));
        if !held && super::loop_site_installation::site_parked(site) {
            super::loop_site_installation::unpark_loop_site(&records[site.header as usize], site);
        }
    }
}

/// `requicken_at` of a record holding a kernel (`kernel_at`): the record's own handler (which the kernel runs after
/// itself) becomes `handler`, and the record keeps the kernel. `false` for any other record.
#[inline(always)]
pub(crate) unsafe fn requicken_kernel(base: Ip, ip: Ip, row: LaneRow) -> bool {
    unsafe { kernel_at(base, ip) }
        .map(|kernel| kernel.original.set(row))
        .is_some()
}

/// The kernel the live record `ip` of the view whose first record is `base` holds (`loop_kernel_head`), if it holds one.
///
/// # Safety
/// `base` is the first record of the view holding `ip`, and `ip` is a live record of it.
pub(crate) unsafe fn kernel_at<'a>(base: Ip, ip: Ip) -> Option<&'a LoopKernel> {
    // SAFETY: the caller's contract; a record holding the head names a live kernel of its view (`install_loop_kernels`).
    let kind = unsafe { record_kind(base, ip) };
    (kind == lane_row!(loop_kernel_head).kind())
        .then(|| unsafe { &*(&*KERNELS.get())[usize::from((*ip).call_link.get())] })
}

/// Runs `kernel` at its head record `ip` (`LoopKernel::run`), the interpreter's head and the b-jit's entry edge
/// (`compiled::base_body::kernel_step_in_lane`) alike: whether it ran any iteration. One that declines too often stands down.
pub(crate) unsafe fn enter_kernel(
    kernel: &LoopKernel,
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
) -> bool {
    let ran = unsafe { kernel.run(cx, r, ip) };
    if kernel.declines.get() >= KERNEL_SHORT_DECLINES {
        kernel.stand_down(unsafe { (*cx).base }, ip);
    }
    ran
}

script_handler! {
    /// A loop's head record holding its kernel (`LoopKernel`): its arrival is the loop's edge
    /// (`EdgeAt::Kernel`), whose staged `BackEdge` row runs the loop as far as the kernel can, then the
    /// record's own handler.
    fn loop_kernel_head<>(cx, r, ip, i, view) {
        // SAFETY: the record names a live kernel of its view (`install_loop_kernels`).
        let kernel = unsafe { &*(&*KERNELS.get())[usize::from(i.call_link.get())] };
        let mut frame = crate::dispatch_fast::lane_frame::LaneFrame::<ACC_NONE>::new(r, Carried::script_in(cx, view))
            .at_loop_edge(cx, ip, crate::dispatch_fast::lane_frame::EdgeAt::Kernel(kernel));
        // The loop's own records continue from where the kernel left the registers: its
        // head runs, then its test, which fails where the kernel ran the whole loop.
        loop_edge_step(&mut frame);
        sibling!(cx, kernel.original(), r, ip, Carried::script_in(cx, view))
    }
}

impl Drop for LoopKernel {
    fn drop(&mut self) {
        // SAFETY: the registry is this thread's, and no kernel runs while its view drops.
        let kernels = unsafe { &mut *KERNELS.get() };
        if let Some(entry) = kernels.get_mut(usize::from(self.slot)) {
            *entry = std::ptr::null();
        }
        // Trailing free slots name no kernel, so the registry gives them back: it keeps only
        // as many slots as its live kernels reach, not the peak of every view ever derived.
        while kernels.last().is_some_and(|entry| entry.is_null()) {
            kernels.pop();
        }
        if kernels.capacity() > REGISTRY_SHRINK_FACTOR * kernels.len().max(REGISTRY_MIN_SLOTS) {
            kernels.shrink_to_fit();
        }
    }
}
