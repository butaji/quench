//! The add row's and the naming row's planning inputs from the VM's recorded transitions, and the
//! interpreter's reading of them. Runtime only: it names the heap, which the stencil build does not compile.

use super::Concrete;
use super::add::{Edge, add_property};
use super::naming::{name_form, set_function_name};
use super::object::Form;
use super::store::recorded_fact;
use crate::heap::{Heap, NATIVE_OBJECT_LAYOUT as OBJECT};
use crate::value_vec::range_has_room;
use quench_edge::{LayoutId, ShapeId, class_of};

#[quench_macros::test_visible]
/// One resolved shape transition as an add site records it: objects of `before` take the value at
/// `slot`, their storage length, and move to `after`. The staged rows run it on records of exactly
/// the layout `layouts[0]` (`heap::layouts`: prototype link, flags, shape and storage form), which
/// the add moves to `layouts[1]` (`Object::layout_with_shape`): one id compare proves the shape,
/// the link and the integrity bits, and one id store moves the record.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Transition {
    pub(crate) before: ShapeId,
    pub(crate) after: ShapeId,
    pub slot: u16,
    pub layouts: [LayoutId; 2],
}

/// An add site as compiled code holds it: the transition the site recorded and, for an add the
/// prototype chain could intercept (a `SetField`, which finds setters and read-only inherited names),
/// the prototype link its chain proof holds for and the `depth` prototypes from it the proof read.
/// The proof is a Stable fact: the code needs only the receiver's link, and retires when a prototype
/// of that chain changes its layout (`Heap::record_prototype_chain`). A define consults no chain,
/// so it holds no link.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AddSite {
    pub transition: Transition,
    pub link: Option<u32>,
    pub depth: u8,
}

impl Transition {
    /// The staged rows' edge: the layouts, and the slot.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn edge(self) -> Edge<u64> {
        let [before, after] = self.layouts.map(|layout| u64::from(layout.raw()));
        Edge {
            before,
            after,
            slot: u64::from(self.slot),
        }
    }

    /// The storage form that can take the add without growing, a fact of the slot alone: a packed
    /// object has a free half below the inline count, and an arena range of `slot` values has
    /// room for one more where its capacity class says (`range_has_room`). `None` where neither
    /// form fits, so the VM's add, which allocates, is the only one.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn form(self) -> Option<Form> {
        let slot = usize::from(self.slot);
        match (slot < OBJECT.inline_property_count, range_has_room(slot)) {
            (true, true) => Some(Form::Either),
            (true, false) => Some(Form::Packed),
            (false, true) => Some(Form::Arena),
            (false, false) => None,
        }
    }
}

/// The interpreter's reading of `add_property`: `value` added to object record `record_id` of
/// `heap` along `transition`, in the storage `form` the caller read off it (`Transition::form`);
/// false changes nothing and leaves the add to the VM.
///
/// # Safety
/// `record_id` names a live object record of `heap`, whose exact shape's storage length is the
/// transition's slot where the shape matches (the row proves the shape before any write).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn concrete_add_property(
    heap: &mut Heap,
    record_id: u32,
    transition: Transition,
    form: Form,
    value: crate::Value,
) -> bool {
    // SAFETY: the caller's contract.
    unsafe { concrete_add::<false>(heap, record_id, transition, form, value) }
}

/// `concrete_add_property` of a value the after-shape's slot observation already holds, into the
/// inline (packed) storage of the record: the add slot observation would see nothing of
/// (`Heap::add_observation_holds`), whose narrow word needs no slot encoding.
///
/// # Safety
/// As `concrete_add_property`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn concrete_add_property_held(
    heap: &mut Heap,
    record_id: u32,
    transition: Transition,
    value: crate::Value,
) -> bool {
    // SAFETY: the caller's contract.
    usize::from(transition.slot) < OBJECT.inline_property_count
        && unsafe { concrete_add::<true>(heap, record_id, transition, Form::Packed, value) }
}

/// `add_property` on the interpreter's stage, `HELD` as there.
///
/// # Safety
/// As `concrete_add_property`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
unsafe fn concrete_add<const HELD: bool>(
    heap: &mut Heap,
    record_id: u32,
    transition: Transition,
    form: Form,
    value: crate::Value,
) -> bool {
    // SAFETY: the caller's contract; the gate reads the heap before any write.
    let record = unsafe { heap.unlogged_object_record(record_id) } as u64;
    // The added slot's recorded type of the after-shape, where the value's class is within it.
    let fact = recorded_fact(heap, transition.after, transition.slot, &class_of(value.to_bits()));
    let mut stage = Concrete::storing(heap);
    add_property::<_, HELD>(
        &mut stage,
        record,
        u64::from(record_id),
        transition.edge(),
        (form, fact),
        value.to_bits(),
        (),
    )
    .is_some()
}

/// The interpreter's reading of `naming::set_function_name`: the function record `record_id` of
/// `heap` named `name` (the word of the name's string) along `transition`, whose slot is its `name`'s
/// and whose before and after shapes the naming made; `empty` is the word of the empty string the
/// function holds as its name. False changes nothing and leaves the naming to the VM.
///
/// # Safety
/// `record_id` names a live function record of `heap`, whose exact shape the row proves before any write.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn concrete_set_function_name(
    heap: &mut Heap,
    record_id: u32,
    transition: Transition,
    empty: u64,
    name: crate::Value,
) -> bool {
    // SAFETY: the caller's contract; the gate reads the heap before any write.
    let record = unsafe { heap.unlogged_function_object(record_id) } as u64;
    let fact = recorded_fact(heap, transition.after, transition.slot, &class_of(name.to_bits()));
    let mut stage = Concrete::storing(heap);
    set_function_name(
        &mut stage,
        record,
        u64::from(record_id),
        (transition.edge(), empty),
        (name_form(transition.slot), fact),
        name.to_bits(),
        (),
    )
    .is_some()
}

#[cfg(test)]
#[path = "add_plan/tests.rs"]
mod tests;
