//! The guard rows of the heap rows: a captured declaration's entry test, a declared parameter, a prototype, a shape, and the
//! stores' specialization (`heap_rows.rs`).

use super::*;

/// A captured declaration's entry test (`base_region::link::entry_rows`): the depth-0 capture at the slot of holes 0
/// (bound) and 1 (byte offset) of the activation's captures (the window's `CONTEXT_BODY` word, written by the call that
/// enters it) holds exactly the word of hole 2, else the entry leaves with nothing written. The slot read takes its two
/// site holes from hole 0 on (`environment::slot_address`), so the expected word is past them.
#[inline(always)]
fn capture_identity_row(s: S) -> Out {
    let captures = context_word(s.frame, CONTEXT_BODY);
    let held = step_capture_identity_of(
        &mut StencilStage::from_hole(0),
        (capture_values(captures), capture_len(captures)),
        hole::<0>() as u16,
        hole64::<HOLE_B>(),
        (),
    );
    if held.is_some() { Out::Next(s) } else { Out::Exit(s) }
}

/// A declared parameter's entry test: the frame slot at hole 0 holds a word whose tag-decided languages
/// meet the declared mask at hole 1 (`guard::declared`); any other word leaves with nothing written.
#[inline(always)]
fn declared_row(s: S) -> Out {
    let source = word_at(s.frame, hole::<0>());
    let mut frame = Places::new::<MEM, MEM, MEM>(s);
    let held = step_guard_declared_of::<{ op_kind::GUARD_DECLARED }, _, _>(
        &mut StencilStage::from_hole(0),
        &mut frame,
        source,
        hole64::<HOLE_A>(),
    );
    finish(frame, held)
}

/// `GuardPrototype`: continues where the object at the frame offset in hole 0 is a direct object of the exact shape in
/// hole 1's low half whose prototype link is its high half (`HELD_LINK_AT`), its record read from the object record table
/// (`guard::prototype`); any other object leaves with nothing written.
#[inline(always)]
fn prototype_row(s: S) -> Out {
    let receiver = hole64::<HOLE_A>();
    let source = word_at(s.frame, hole::<0>());
    let records = word_at(payload(&s), JS_STEP_OBJECT_RECORD_BASE);
    let mut frame = Places::new::<MEM, MEM, MEM>(s);
    let held = step_guard_prototype_of::<{ op_kind::GUARD_PROTOTYPE }, _, _>(
        &mut StencilStage::from_hole(0),
        &mut frame,
        source,
        records,
        receiver & u64::from(u32::MAX),
        receiver >> HELD_LINK_AT,
    );
    finish(frame, held)
}

/// `GuardShape`: continues where the object at the frame offset in hole 0 is a direct object of the exact shape in hole 1
/// (its record read from the object record table) in storage `form`; `Arena` compares the layout id in hole 1 instead.
/// Any other object leaves with nothing written.
#[inline(always)]
fn shape_row(s: S, form: Form) -> Out {
    let source = word_at(s.frame, hole::<0>());
    let records = word_at(payload(&s), JS_STEP_OBJECT_RECORD_BASE);
    let mut frame = Places::new::<MEM, MEM, MEM>(s);
    let held = step_guard_shape_of::<{ op_kind::GUARD_SHAPE }, _, _>(
        &mut StencilStage::from_hole(0),
        &mut frame,
        source,
        records,
        hole64::<HOLE_A>(),
        form,
    );
    finish(frame, held)
}

/// `GuardStores`: continues where the run's dispatch says its stores specialized (`JS_STEP_STORES_SPECIALIZED`), else leaves
/// with nothing written (`slot_store::store_admitted`).
#[inline(always)]
fn stores_row(s: S) -> Out {
    let specialized = word_at(payload(&s), JS_STEP_STORES_SPECIALIZED);
    let mut frame = Places::new::<MEM, MEM, MEM>(s);
    let held = step_guard_stores_of::<{ op_kind::GUARD_STORES }, _, _>(
        &mut StencilStage::from_hole(0),
        &mut frame,
        specialized,
    );
    finish(frame, held)
}

/// The guard row of kind `KIND` (`heap_rows::family`'s `Guard`): each guard runs its own proof, and `STORES_ROW` is the last.
#[inline(always)]
pub(super) fn run<const KIND: u8>(s: S) -> Out {
    match KIND {
        DECLARED_ROW => declared_row(s),
        CAPTURE_IDENTITY_ROW => capture_identity_row(s),
        PROTOTYPE_ROW => prototype_row(s),
        SHAPE_ROW => shape_row(s, Form::Either),
        SHAPE_FLAT_ROW => shape_row(s, Form::Arena),
        _ => stores_row(s),
    }
}
