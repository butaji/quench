//! The lane's registry of inlined views, by the address of their records: a slow path's PC is the
//! original's whichever view the run is in, and a program arena that drops takes its views out.
use crate::compiled::lane_unit::{InlinedCall, Origin};
use quench_runtime::vm::engine_types::{Ip, LaneView};
use std::cell::{Cell, RefCell};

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

/// The span of no inlined view: every record lies outside it.
const NO_SPAN: (usize, usize) = (usize::MAX, 0);

thread_local! {
    /// The lane's inlined views, by the address of their first record.
    static INLINED: RefCell<Vec<InlinedView>> = const { RefCell::new(Vec::new()) };
    /// The span every inlined view's records lie in (`NO_SPAN` while there are none): one test
    /// tells a record of no inlined view.
    static SPAN: Cell<(usize, usize)> = const { Cell::new(NO_SPAN) };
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

/// Forgets the inlined views made of or over `views`, a program arena's chunk that drops
/// (`LaneViews`), and narrows the span to the views left.
#[unsafe(no_mangle)]
fn quench_engine_forget_lane_views(views: &[LaneView]) {
    let dropped = views.as_ptr_range();
    let stays =
        |view: &InlinedView| !dropped.contains(&view.view) && !dropped.contains(&view.original);
    INLINED.with(|inlined| {
        let mut inlined = inlined.borrow_mut();
        let before = inlined.len();
        inlined.retain(stays);
        if inlined.len() != before {
            let span = inlined.iter().fold(NO_SPAN, |(low, high), view| {
                (low.min(view.start), high.max(view.end))
            });
            SPAN.with(|cell| cell.set(span));
        }
    });
}
const _: quench_runtime::vm::layer_hooks::signatures::forget_lane_views =
    quench_engine_forget_lane_views;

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
