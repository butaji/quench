//! The element rows' store side: `base[key] = value` through a kept typed view, a present dense
//! element replaced in place, or an added element, else the VM's store.

use super::*;
use crate::staged::AllocKind;

/// `base[key] = value` for a typed array whose view the frame kept: the Number `value` converted
/// to the element's kind. Any other value, key or index leaves at the frame's miss edge.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn write_typed<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    view: TypedView<S::Word>,
    (value, key): (Register, Register),
) -> Option<S::Word> {
    let miss = frame.miss();
    #[cfg(not(stencil_build))]
    if let super::super::typed_elements::ViewKind::Bits(bits) = view.kind {
        let truth = frame.truthiness(stage, value)?;
        let index = frame.index_key(stage, Operand::register(key), miss)?;
        let index = stage.uextend32(index);
        return Some(bits.write(stage, view.values, index, truth));
    }
    // The frame can supply the low word directly for wrapping integer kinds.
    if let super::super::typed_elements::ViewKind::Static(native) = view.kind
        && native.wraps_int32()
        && let Some(int) = frame.wrapping_element(stage, Operand::register(value))
    {
        let index = frame.index_key(stage, Operand::register(key), miss)?;
        let index = stage.uextend32(index);
        typed_write_int(stage, view, index, int, miss)?;
        return Some(int);
    }
    let number = frame
        .number_operand(stage, Operand::register(value), miss)
        .map(|number| number.word())?;
    let index = frame.index_key(stage, Operand::register(key), miss)?;
    let index = stage.uextend32(index);
    typed_write(stage, view, index, number, miss)?;
    Some(number)
}

/// Replacement and addition have the same owner and value. Prove the barrier
/// once before branching since neither path can call into the VM between stores.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn admit_store<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fact: Type,
    object: S::Word,
    word: S::Word,
    miss: S::Miss,
) -> Option<()> {
    if fact.is_subtype(Type::IMMEDIATE) {
        let open = stage.immediate_store_open();
        stage.guard(open, miss)
    } else {
        stage.heap_read();
        frame.array_store_gate(stage, object, word, miss)
    }
}

/// The present dense element of `object` replaced in place with `word`, where the array owns its
/// backing alone and the value needs no barrier log (an immediate type, or the frame's gate).
/// In line as `write_step` is: the hot store of every element write row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn store_present<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    tagged_key: S::Word,
    (object, word): (S::Word, S::Word),
    general: S::Miss,
) -> Option<()> {
    use super::super::elements::{admit_span_hole, replace_with};
    let Some(view) = frame.proved_view(stage, object, true) else {
        return decline(stage, general);
    };
    let (view, index) = span_access(stage, view, tagged_key);
    replace_with(stage, view, index, word, general, #[inline(always)] |stage| {
        frame.addition_records(stage)?;
        admit_span_hole(stage, |stage| frame.index_free_chain(stage), object, general)
    })
}

/// Leaves at `miss` unconditionally: a store that no proof of its array's storage gives takes the general step, which
/// checks the array's integrity itself. Nothing past it runs, so the result is `None`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decline<S: Stage, T>(stage: &mut S, miss: S::Miss) -> Option<T> {
    let zero = stage.constant(0);
    let taken = stage.ne_imm(zero, 0u32);
    stage.guard(taken, miss)?;
    None
}

/// `base[key] = value` adding the element (`elements::store_added`): a hole filled or the slot at
/// the length appended, in place, under the held index-free chain proof and the array's write
/// barrier; any other store leaves at `miss` for the VM. An addition needs the ordinary-elements
/// proof the row rests on (`rests_on_ordinary`), which stands for the array's extensibility.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn store_added<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (object, key, word): (S::Word, S::Word, S::Word),
    miss: S::Miss,
) -> Option<()> {
    if !frame.rests_on_ordinary() {
        return decline(stage, miss);
    }
    stage.allocate(AllocKind::Storage);
    stage.heap_read();
    frame.addition_records(stage)?;
    stage.heap_read();
    let chain = frame.index_free_chain(stage)?;
    let clear_shape = frame.lookup_clear_shape(stage);
    super::super::elements::store_added(stage, (chain, clear_shape), (object, key, word), miss)
}

/// The store the frame's plan writes whole, growing the array where the plan grows it (`ElementFrame::growth_within`):
/// a key within the length writes in place, a key past it takes the frame's growth edge (`grow_store`), which writes
/// the element itself. Both arms are the frame's, so the frame sits in a cell that each arm borrows in turn.
#[cfg(not(stencil_build))]
#[inline]
fn planned_store<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (value, base, key): (Register, Register, Register),
) -> Option<S::Word> {
    let Some(within) = frame.growth_within(stage) else {
        return frame.planned_element_store(stage, base, key, value);
    };
    let frame = std::cell::RefCell::new(frame);
    stage.choose_leaving(
        within,
        |stage| frame.borrow_mut().planned_element_store(stage, base, key, value),
        |stage| frame.borrow_mut().grow_store(stage, value),
    )
}

/// The store the frame's facts decide, where they decide one: the named store of the atom a key the frame proves
/// named names (`ElementFrame::named_key`), or the element its plan places (`planned_element_store`). `None` where
/// they decide none, and the store takes its view.
#[cfg(not(stencil_build))]
#[inline]
fn planned_write<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (value, base, key): (Register, Register, Register),
) -> Option<Option<S::Word>> {
    let Some(atom) = frame.named_key(Operand::register(key)) else {
        return planned_store(stage, frame, (value, base, key)).map(Some);
    };
    let (miss, site) = (frame.miss(), crate::bytecode::SHARED_UNCACHED_SITE);
    let stored = super::super::property_write::set_field(
        stage,
        frame,
        (value, Some(base)),
        (atom, site),
        miss,
    );
    Some(stored)
}

/// `base[key] = value`: the present dense element replaced in place where the array owns its
/// backing alone and the value needs no barrier log (an immediate type, or the frame's gate),
/// else the VM's store; a typed array's element where the frame kept the view of one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn write<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (value, base, key): (Register, Register, Register),
) -> Option<S::Word> {
    #[cfg(not(stencil_build))]
    if let Some(word) = planned_write(stage, frame, (value, base, key)) {
        return word;
    }
    let miss = frame.miss();
    let object = frame.tagged(stage, base);
    if let Some(ElementView::Typed(view)) = frame.kept_view(stage, object, true) {
        return write_typed(stage, frame, view, (value, key));
    }
    let fact = frame.value_fact(value);
    let word = frame.tagged(stage, value);
    let key = Operand::register(key);
    // Every operand's tagged word is made before the paths split, so the join sees only words
    // both paths dominate.
    let tagged_key = frame.key_word(stage, key)?;
    admit_store(stage, frame, fact, object, word, miss)?;
    frame.stored(
        stage,
        Owner::Register(base),
        miss,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage, frame, general| store_present(stage, frame, tagged_key, (object, word), general),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage, frame, miss| store_added(stage, frame, (object, tagged_key, word), miss),
    )?;
    Some(word)
}
