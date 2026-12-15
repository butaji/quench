//! The environment rows: a capture slot, a slot of the environment window's storage, and the
//! global object's slot, each read, stored or defined. The capture, environment and global-name
//! rows run the staged names step over the stencil frame `Places` (`places.rs`, `places_environment.rs`),
//! whose operation the family `stencil_rows/environment.rs` builds. The lexical rows run the same
//! names over `Planned` with the binding's address (`lexical_frame`).

use crate::codes::{
    CALLEE_CAPTURE_ROW, CAPTURE_ROW, CAPTURE_SET_ROW, ENV_ROW, ENV_SET_ROW, GLOBAL_READ_ROW,
    GLOBAL_STORE_ROW, LEXICAL_READ_ROW, LEXICAL_WRITE_ROW,
};
use crate::layout::{JS_STEP_PROPERTY_BUFFER, PROPERTY_BUFFER_BASE};
use crate::numeric::{HOLE_A, HOLE_B, Out, S, deliver};
use crate::places::{DEST, LEFT, Places, settle, tagged_place};
use crate::places_property::lexical_frame;
use crate::stage::StencilStage;
use crate::staged::stencil_rows::{
    global_write_row, name_read_row, step_capture_read_of, step_capture_store_of, step_env_read_of,
    step_env_store_of,
};
use crate::staged::{Stage, StagedRecordSpace, op_kind, step_names_of};
use crate::words::{hole, hole64};
use crate::words::word_at;

/// The depth-0 capture slot (holes 1 and 2): read into the destination (`LoadCapture`), or, where `WRITE`, the value operand
/// (hole 0, the frame's destination place `P`) stored into it, where the run's slots admit every direct store
/// (`StoreCapture`). A hit continues at TAKEN.
#[inline(always)]
fn capture_row<const WRITE: bool, const P: u8>(s: S) -> Out {
    let mut stage = StencilStage::from_hole(HOLE_A);
    let mut frame = if WRITE { Places::new::<P, P, 0>(s) } else { Places::new::<P, 0, 0>(s) };
    let step = if WRITE {
        step_capture_store_of::<{ op_kind::STORE_CAPTURE }, _, _>(&mut stage, &mut frame, DEST)
    } else {
        step_capture_read_of::<{ op_kind::LOAD_CAPTURE }, _, _>(&mut stage, &mut frame, DEST)
    };
    settle(frame, step, Out::Taken)
}

/// The slot (holes 1 and 2) of the environment window's storage: read into the destination (`LoadEnvLocal`), or, where
/// `WRITE`, the value operand (hole 0, the frame's destination place `P`) stored into it. The storage's own dense run,
/// whether the window holds its locals in place or an environment's slots. A hit continues at TAKEN.
///
/// A store is the plain store of an initialized binding, which its caller proved no heap reference
/// (`base_region::steps::plan_fast`), so the environment's write barrier has nothing to record; or, where `DEFINE`, the
/// define that `environment_write` answers for every binding state.
#[inline(always)]
fn env_row<const WRITE: bool, const P: u8, const DEFINE: bool>(s: S) -> Out {
    let mut stage = StencilStage::from_hole(HOLE_A);
    let mut frame = if WRITE { Places::new::<P, P, 0>(s) } else { Places::new::<P, 0, 0>(s) };
    let step = if WRITE {
        step_env_store_of::<{ op_kind::STORE_ENV_LOCAL }, _, _>(&mut stage, &mut frame, DEST, DEFINE)
    } else {
        step_env_read_of::<{ op_kind::LOAD_ENV_LOCAL }, _, _>(&mut stage, &mut frame, DEST)
    };
    settle(frame, step, Out::Taken)
}

/// The global object's slot (hole 2: its byte offset) read into the destination, as the staged `LoadName`
/// with no binding fact about the name (`GlobalBinding::Dynamic`), whose global read the frame answers.
#[inline(always)]
fn global_read_row<const D: u8>(s: S, payload: usize) -> Out {
    let header = word_at(payload, JS_STEP_PROPERTY_BUFFER) as usize;
    let mut stage = StencilStage::with_values(HOLE_B, word_at(header, PROPERTY_BUFFER_BASE));
    let mut frame = Places::new::<D, 0, 0>(s);
    let step = step_names_of::<{ op_kind::LOAD_NAME }, _, _>(&mut stage, &mut frame, name_read_row(DEST));
    settle(frame, step, Out::Next)
}

/// The first operand stored to the global object's slot (hole 0: the record id), through the store
/// gate where `GATED`: a value that may be a heap reference joins the barrier's log, and a store
/// the property arena observes (`store_watch`) is the VM's. The gate is read-only, so it runs
/// before the staged `GlobalWrite`, which leaves at the same edge where the layout fails.
#[inline(always)]
fn global_store_row<const A: u8, const GATED: bool>(s: S, payload: usize) -> Out {
    let header = word_at(payload, JS_STEP_PROPERTY_BUFFER) as usize;
    let mut stage = StencilStage::storing(HOLE_B, word_at(header, PROPERTY_BUFFER_BASE), payload);
    if GATED {
        let open = stage.store_gate(
            StagedRecordSpace::Object,
            hole::<0>() as u64,
            tagged_place::<A, HOLE_A>(&s),
        );
        need!(s, stage.guard(open, ()));
    } else {
        // An ungated value is immediate: it needs no log unless old records keep counts.
        let open = stage.immediate_store_open();
        need!(s, stage.guard(open, ()));
    }
    let mut frame = Places::new::<0, A, 0>(s);
    let step = step_names_of::<{ op_kind::GLOBAL_WRITE }, _, _>(&mut stage, &mut frame, global_write_row(LEFT));
    settle(frame, step, Out::Next)
}

/// The global lexical binding at the address in hole 1 (a read) or hole 2 (a write): read into the destination, as the staged
/// `LoadName` whose binding is `GlobalBinding::Lexical` (`Planned::lexical`, the frame's `global_lexical`,
/// `staged::lexical_read`); or, where `WRITE`, the first operand (hole 1) stored to the initialized binding as the staged
/// `GlobalWrite` (`Places::global_write`): the binding is read live, then its cell is one write. A hit continues
/// at NEXT; a binding in its dead zone leaves.
#[inline(always)]
fn lexical_row<const WRITE: bool, const P: u8>(s: S) -> Out {
    let mut stage = StencilStage::from_hole(0);
    if WRITE {
        let mut frame = lexical_frame::<0, P, 0>(s, hole64::<HOLE_B>());
        let step = step_names_of::<{ op_kind::GLOBAL_WRITE }, _, _>(&mut stage, &mut frame, global_write_row(LEFT));
        settle(frame, step, Out::Next)
    } else {
        let mut frame = lexical_frame::<P, 0, 0>(s, hole64::<HOLE_A>());
        let step = step_names_of::<{ op_kind::LOAD_NAME }, _, _>(&mut stage, &mut frame, name_read_row(DEST));
        settle(frame, step, Out::Next)
    }
}

/// The capture slot of an inlined callee at the address in hole 1: the closure the site guards or holds is fixed, so its
/// environment's slot is too, and the row is the staged read every capture row makes of its slot (`environment::capture_at`).
#[inline(always)]
fn callee_capture_row<const D: u8>(s: S) -> Out {
    let mut stage = StencilStage::from_hole(0);
    deliver::<D>(
        s,
        need!(
            s,
            crate::staged::environment::capture_at(&mut stage, hole64::<HOLE_A>(), ())
        ),
    )
}

/// The environment row of kind `KIND`.
#[inline(always)]
pub(crate) fn run<const KIND: u8, const ENTRY: bool, const D: u8, const A: u8>(
    s: S,
    payload: usize,
) -> Out {
    match KIND {
        CAPTURE_ROW => capture_row::<false, D>(s),
        CAPTURE_SET_ROW => capture_row::<true, A>(s),
        ENV_ROW => env_row::<false, D, false>(s),
        ENV_SET_ROW => env_row::<true, A, false>(s),
        GLOBAL_READ_ROW => global_read_row::<D>(s, payload),
        GLOBAL_STORE_ROW => global_store_row::<A, ENTRY>(s, payload),
        LEXICAL_READ_ROW => lexical_row::<false, D>(s),
        LEXICAL_WRITE_ROW => lexical_row::<true, A>(s),
        CALLEE_CAPTURE_ROW => callee_capture_row::<D>(s),
        _ => env_row::<true, A, true>(s),
    }
}
