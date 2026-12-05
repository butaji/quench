//! The inlined views of the lane (N7): a function's second record array, derived from its inlining
//! unit (`compiled::lane_unit::unit`), whose records run the callees its call sites link in place.
//! The function's own view stays: it owns every per-PC table, and a run in the inlined view leaves
//! to it at any caller origin (`record_pc`). This registry maps an inlined record to its origin by
//! the record's address, so a slow path's PC is the original's whichever view the run is in.

#[allow(unused_imports)]
use crate::ext_traits::*;

/// Where a call's passed-argument count and receiver sit in its record's `imm` word (`mark_call`).
const FILL_SHIFT: u32 = 8;
const RECEIVER_SHIFT: u32 = 16;
#[allow(unused_imports)]
use super::*;
use crate::compiled::lane_unit::{InlinedCall, Origin};
use quench_runtime::vm::engine_types::{Ip, LaneView};
use std::cell::{Cell, RefCell};

#[path = "inlined_views/construction.rs"]
mod construction;
use construction::install;
pub(crate) use construction::make_inlined_view;

/// One inlined view: its records' address range, the origin of each record, the frames it inlines,
/// and the function's own view.
pub(crate) struct InlinedView {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) origins: Box<[Origin]>,
    pub(crate) frames: Box<[InlinedCall]>,
    pub(crate) caller_registers: u16,
    pub(crate) view: *const LaneView,
    pub(crate) original: *const LaneView,
}

thread_local! {
    /// The lane's inlined views, by the address of their first record.
    static INLINED: RefCell<Vec<InlinedView>> = const { RefCell::new(Vec::new()) };
    /// The span every inlined view's records lie in (`(usize::MAX, 0)` while there are none): one
    /// test tells a record of no inlined view.
    static SPAN: Cell<(usize, usize)> = const { Cell::new((usize::MAX, 0)) };
}

/// Registers `inlined`, whose records the program store keeps alive with the original's.
pub(crate) fn register(inlined: InlinedView) {
    SPAN.with(|span| {
        let (low, high) = span.get();
        span.set((low.min(inlined.start), high.max(inlined.end)));
    });
    INLINED.with(|views| {
        let mut views = views.borrow_mut();
        let at = views.partition_point(|view| view.start < inlined.start);
        views.insert(at, inlined);
    });
}

/// Whether `ip` may be a record of an inlined view (one test against the span).
#[inline(always)]
pub(crate) fn may_be_inlined(ip: Ip) -> bool {
    let address = ip.addr();
    SPAN.with(|span| {
        let (low, high) = span.get();
        address >= low && address < high
    })
}

/// `f` of the inlined view `ip` is a record of, and the record's index there; `None` for a record of
/// no inlined view.
#[cold]
pub(crate) fn with_inlined<R>(ip: Ip, f: impl FnOnce(&InlinedView, usize) -> R) -> Option<R> {
    let address = ip.addr();
    INLINED.with(|views| {
        let views = views.borrow();
        let at = views
            .partition_point(|view| view.start <= address)
            .checked_sub(1)?;
        let view = &views[at];
        (address < view.end).then(|| {
            f(
                view,
                (address - view.start)
                    / size_of::<quench_runtime::vm::engine_types::LaneInstruction>(),
            )
        })
    })
}

/// The original PC of the record at `ip` of an inlined view: a caller origin's own PC, an inlined
/// origin's outermost call (the activation the original view would be at). `None` for a record of no
/// inlined view.
#[cold]
pub(crate) fn original_pc(ip: Ip) -> Option<usize> {
    with_inlined(ip, |view, index| match view.origins[index] {
        Origin::Caller(pc) => pc as usize,
        Origin::Inlined { frame, .. } => {
            let mut frame = frame;
            while let Some(parent) = view.frames[frame].parent {
                frame = parent;
            }
            view.frames[frame].call as usize
        }
    })
}

/// The inlined view a function's own view `original` runs new activations in, if one is made.
pub(crate) fn inlined_of(original: *const LaneView) -> Option<*const LaneView> {
    INLINED.with(|views| {
        views
            .borrow()
            .iter()
            .find(|view| std::ptr::eq(view.original, original))
            .map(|view| view.view)
    })
}

/// Where the run continues once it leaves the inlined record at `ip` with registers `r`: at a caller
/// origin, the same PC of the function's own records; inside an inlined frame, the frames its
/// calls make (`body_inlined_activation_in_lane`), at the callee's own record.
pub(crate) fn leave(
    cx: *mut super::LaneContext,
    r: super::Registers,
    ip: Ip,
) -> (super::Registers, Ip, super::Carried) {
    let (origin, original, frames, caller_registers) = with_inlined(ip, |view, index| {
        (
            view.origins[index],
            view.original,
            view.frames.to_vec(),
            view.caller_registers,
        )
    })
    .expect("a leave is of an inlined record");
    // SAFETY: the function's own view outlives the run.
    let records = unsafe { (*original).records() };
    // SAFETY: the running lane's context.
    unsafe { (*cx).base = records };
    match origin {
        // SAFETY: the original view holds a record for each of the function's PCs.
        Origin::Caller(pc) => (
            r,
            unsafe { records.add(pc as usize) },
            super::carried_at_in_lane(cx, original, r, pc),
        ),
        Origin::Inlined { frame, pc } => {
            let _ = caller_registers;
            materialize(cx, r, records, original, &frames, frame, pc)
        }
    }
}

/// The activations the calls of inlined `frame` and the frames around it make, outermost first
/// (`push_passed_in_lane`), each holding its registers as the unit's window `r` holds them; the
/// innermost's record at `pc`. Each marker proved its callee the frame's.
fn materialize(
    cx: *mut super::LaneContext,
    r: super::Registers,
    records: Ip,
    original: *const LaneView,
    frames: &[InlinedCall],
    frame: usize,
    pc: u32,
) -> (super::Registers, Ip, super::Carried) {
    let mut chain = vec![frame];
    while let Some(parent) = frames[*chain.last().expect("a chain has a frame")].parent {
        chain.push(parent);
    }
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let (mut registers, mut records, mut view) = (r, records, original);
    for &index in chain.iter().rev() {
        (registers, records, view) =
            enter_inlined_call(cx, code, frames, index, r, registers, records);
    }
    // SAFETY: the innermost activation's view holds a record for each of its function's PCs.
    (
        registers,
        unsafe { records.add(pc as usize) },
        super::carried_at_in_lane(cx, view, registers, pc),
    )
}

/// Pushes the activation of the inlined call `frames[index]`, made from the parent's `records` and
/// the window `registers` holds. Returns the callee's registers, its records and its view.
fn enter_inlined_call(
    cx: *mut super::LaneContext,
    code: &quench_runtime::ResidualProgram,
    frames: &[InlinedCall],
    index: usize,
    caller: super::Registers,
    registers: super::Registers,
    records: Ip,
) -> (super::Registers, Ip, *const LaneView) {
    let call = frames[index];
    let vm = unsafe { super::vm(cx) };
    let target = inlined_callee_target(vm, code, &call);
    // SAFETY: the record is the call's in its parent's records.
    let record = unsafe { records.add(call.call as usize) };
    let parent = call.parent_base(frames);
    let this = super::call_this_in_lane(vm, &target, registers.get(call.receiver - parent))
        .expect("a direct-object receiver binds itself");
    // SAFETY: the call's window of `registers` holds its values.
    let passed = unsafe {
        registers
            .0
            .add(usize::from(call.window - parent))
            .cast_const()
    };
    let (callee_registers, _) = super::push_passed_in_lane::<false, false>(
        cx,
        registers,
        record,
        &target,
        passed,
        call.arguments,
        this,
        false,
    );
    copy_inlined_values(callee_registers, caller, &call);
    // SAFETY: the running lane's context, whose base the push made the callee's records.
    (callee_registers, unsafe { (*cx).base }, target.view)
}

/// Copies the values the inlined `call` passes from the unit's window `caller` into its callee's
/// registers `callee`, the call's own registers past its base.
fn copy_inlined_values(callee: super::Registers, caller: super::Registers, call: &InlinedCall) {
    for register in 0..call.registers {
        callee.set(register, caller.get(call.base + register));
    }
}

/// The cached call target of an inlined call's callee, copied out of the cache where the cache holds it.
fn inlined_callee_target(
    vm: &mut Vm,
    code: &quench_runtime::ResidualProgram,
    call: &InlinedCall,
) -> ScriptCallTarget {
    let callee = call
        .target
        .identity()
        .expect("an inlined callee has its identity");
    // SAFETY: copy the cache row before anything changes the cache.
    vm.script_call_entry(callee)
        .map(|target| unsafe { *target })
        .or_else(|| vm.resolve_script_call_target(code, callee))
        .expect("an inlined callee resolves")
}

/// The record the general path runs for a lane exit at `ip`, a record of an inlined view: the
/// function's own, once the run leaves the view (`leave`).
#[cold]
#[inline(never)]
pub(crate) fn leave_at_exit(cx: *mut super::LaneContext, ip: Ip) -> Ip {
    // The span holds other records too.
    if with_inlined(ip, |_, _| ()).is_none() {
        return ip;
    }
    // SAFETY: the running lane's context; its registers are the inlined activation's.
    let r = unsafe { (*cx).registers };
    leave(cx, r, ip).1
}

/// Makes and installs the inlined view of the function running the leaf call at `ip`, once the
/// call's link is proved (`script_call_leaf_prove_miss`), with every site linked so far, once per
/// function. The interpreter only (no compiled tier claims the view's PCs), and
/// only from the function's own records.
#[cold]
pub(crate) fn note_leaf_site(cx: *mut super::LaneContext, ip: Ip) {
    // SAFETY: the running lane's context.
    if unsafe { (*cx).tiers_run } || may_be_inlined(ip) || !unsafe { (*cx).leaf.call }.is_null() {
        return;
    }
    let function = super::running_function_in_lane(cx);
    // SAFETY: the program's views outlive the lane run.
    let Some(original) = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
    else {
        return;
    };
    let start = original.records().addr();
    let end = start
        + original.records.len() * size_of::<quench_runtime::vm::engine_types::LaneInstruction>();
    if !(start..end).contains(&ip.addr()) || original.entry.facts.get() == 0 {
        return;
    }
    let original: *const LaneView = original;
    // A function keeps one inlined view: the program arena holds every view it stores for the
    // program's life, so a view made anew per proved site would hold each earlier one too.
    if inlined_of(original).is_some() {
        return;
    }
    let Some((view, registers)) = make_inlined_view(cx, function, original) else {
        return;
    };
    install(cx, function, original, view, registers);
}

script_handler! {
    /// The call marker of an inlined frame (`mark_call`): where the callee register holds the frame's
    /// callee and the receiver binds itself (a direct object), the values passed move to the callee's
    /// first registers, its other registers live at entry start `undefined`, and the callee's records
    /// run next.
    /// Any other call leaves at the call (`leave_inlined`), before any of its effects.
    pub(crate) fn inlined_call_marker<>(cx, r, ip, i, view) {
        let receiver = r.get((i.imm() >> 16) as u16);
        if r.get(i.a).to_bits() != i.mode
            || !quench_runtime::staged::value::is_direct_object(&mut quench_runtime::staged::Concrete::new(std::ptr::null()), receiver.to_bits())
        {
            sibling!(leave_inlined as Handler, r, ip, view)
        }
        let (passed, fill) = ((i.imm() & 0xff) as u16, ((i.imm() >> 8) & 0xff) as u16);
        for k in 0..passed {
            r.set(i.c + k, r.get(i.b + k));
        }
        for k in passed..fill {
            r.set(i.c + k, Value::UNDEFINED);
        }
        next!(cx, r, following(ip), view)
    }
}

script_handler! {
    /// Leaves the inlined record at `ip` for the function's own records (`leave`): a marker whose call
    /// is another, and any miss of an inlined callee's record.
    #[cold]
    #[inline(never)]
    pub(crate) fn leave_inlined<>(cx, r, ip, i, view) {
        let (r, ip, carried) = leave(cx, r, ip);
        next!(cx, r, ip, carried)
    }
}
