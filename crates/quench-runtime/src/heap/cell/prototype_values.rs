//! The code that holds a prototype's value as a constant, retired when that value changes.

use crate::code_dependencies::{self as deps, space};
use std::rc::Rc;

// The code that took a value a prototype offers its inheritors as a constant, by the
// prototype's exact shape: a Stable fact (`typed_ir::BindingTime::Stable`). A write to a slot
// of a prototype of that shape (`Object::note_value_write`) retires that code, and so does a
// change of that prototype's own layout (`note_layout_change`). The chain a fact was read
// through (an inherited read's prototypes, an add row's or a membership's chain proof, an
// `instanceof`'s way to its `@@hasInstance`) is the code's own dependency on each prototype of
// it (`code_dependencies::PrototypeChain`, `Heap::subscribe_prototype_chain`), so a change to a
// prototype off every chain the code read leaves it standing. Code whose chain names a link no
// dependency table watches holds the layouts of all prototypes instead
// (`subscribe_prototype_layouts`). The code itself checks nothing per read. Guest heaps and their
// native publications are thread-confined (Rc ownership): another thread's prototype writes never
// retire this thread's code.
//
// Interpreter caches hold their own dependency (`vm::cache_dependents::hold_values`), on the
// holder's values and layout alone: a cache that read the value through a chain holds the chain's
// layouts as well (`Heap::subscribe_prototype_chain`), so a layout change of another prototype
// leaves it standing. No epoch is compared per use.

/// Makes `code` retire when a prototype of exact shape `holder` changes a value or its own
/// layout, or at an event every prototype shares (`advance_prototype_layout_epoch`); `false`
/// where the reader table is full. The chain the value was read through is a dependency of its
/// own (`Heap::subscribe_prototype_chain`).
pub fn subscribe_prototype_values(
    holder: quench_edge::ShapeId,
    code: &Rc<dyn crate::code_dependencies::DependentCode>,
) -> bool {
    deps::subscribe(space::PROTOTYPE_VALUE, holder.raw(), code)
}

/// The one owner of `space::PROTOTYPE_LAYOUT`.
const ANY_PROTOTYPE: u32 = 0;

/// The stamp that retires the code holding a value of a prototype of exact shape `holder` when it changes a value or
/// its own layout (`subscribe_prototype_values`, as a stamp for code a memo holds).
pub fn record_prototype_values(holder: u32) -> quench_rows::Stamp {
    deps::current_stamp(quench_rows::Dep::owner(space::PROTOTYPE_VALUE, holder))
}

/// The stamp that retires the code when any prototype changes its layout (`subscribe_prototype_layouts`, as a
/// stamp).
pub fn record_prototype_layouts() -> quench_rows::Stamp {
    deps::current_stamp(quench_rows::Dep::owner(space::PROTOTYPE_LAYOUT, ANY_PROTOTYPE))
}

/// Makes `code` retire when any prototype changes its layout: the fallback for a fact read
/// through a chain with a link no dependency table watches, so no subject names it
/// (`Heap::subscribe_prototype_chain`). `false` where the reader table is full.
pub fn subscribe_prototype_layouts(code: &Rc<dyn crate::code_dependencies::DependentCode>) -> bool {
    deps::subscribe(space::PROTOTYPE_LAYOUT, ANY_PROTOTYPE, code)
}

/// A write to a value of a prototype of exact shape `holder`: its readers retire, and so does every
/// interpreter record whose hint read through `Dep::prototype(holder)` (`subscribe_prototype_hint`).
pub(super) fn retire(holder: u32) {
    // Retiring drops code, which never writes a prototype, so the table is not reentered.
    deps::retire(space::PROTOTYPE_VALUE, holder.raw());
    deps::retire(space::PROTOTYPE, holder.raw());
}

/// A layout change of a prototype of exact shape `holder`, before it takes effect: the
/// code on its values retires, as its slots may move, and the code whose chain
/// names no subject (`subscribe_prototype_layouts`). Code that read through the prototype
/// retires through its subject (`Heap::subscribe_prototype_chain`).
pub(super) fn note_layout_change(holder: u32) {
    retire(holder);
    deps::retire(space::PROTOTYPE_LAYOUT, ANY_PROTOTYPE);
}

/// Retires all of it: an event every prototype shares (`advance_prototype_layout_epoch`), which takes every
/// prototype dependency the registry holds, so the interpreter's held entries retire with the values.
pub(super) fn reset() {
    deps::reset(space::PROTOTYPE_VALUE);
    deps::reset(space::PROTOTYPE_LAYOUT);
    deps::reset(space::PROTOTYPE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use quench_edge::ShapeId;

    #[test]
    fn prototype_value_readers_retire_on_their_holder_or_a_global_event_on_this_thread() {
        use crate::code_dependencies::{DependentCode, Invalidation, PublishedCode};
        let publish = || {
            let invalidation = Invalidation::default();
            let code = Rc::new(PublishedCode::with_invalidation((), invalidation.clone()));
            (code, invalidation)
        };
        let (holder_code, holder_flag) = publish();
        let (other_code, other_flag) = publish();
        let as_reader = |code: &Rc<PublishedCode<()>>| -> Rc<dyn DependentCode> { code.clone() };
        assert!(subscribe_prototype_values(ShapeId::from_raw(5), &as_reader(&holder_code)));
        assert!(subscribe_prototype_values(ShapeId::from_raw(6), &as_reader(&other_code)));
        std::thread::spawn(super::super::advance_prototype_layout_epoch).join().unwrap();
        assert!(
            !holder_flag.is_set() && !other_flag.is_set(),
            "another VM thread retires none of this thread's code"
        );
        retire(ShapeId::from_raw(5));
        assert!(holder_flag.is_set() && !holder_code.is_published());
        assert!(
            !other_flag.is_set(),
            "a write to another holder shape retires nothing else"
        );
        note_layout_change(ShapeId::from_raw(5));
        assert!(
            !other_flag.is_set(),
            "another holder's layout change retires no other reader"
        );
        super::super::advance_prototype_layout_epoch();
        assert!(
            other_flag.is_set(),
            "an event every prototype shares retires every prototype value reader"
        );
    }

    #[test]
    fn readers_retire_on_their_holders_layout_change_and_unnamed_chains_on_any() {
        use crate::code_dependencies::{DependentCode, PublishedCode};
        let code = Rc::new(PublishedCode::new(()));
        let reader: Rc<dyn DependentCode> = code.clone();
        assert!(subscribe_prototype_values(ShapeId::from_raw(9), &reader));
        let unnamed = Rc::new(PublishedCode::new(()));
        let unnamed_reader: Rc<dyn DependentCode> = unnamed.clone();
        assert!(subscribe_prototype_layouts(&unnamed_reader));
        note_layout_change(10);
        assert!(
            code.is_published(),
            "another prototype's layout change leaves the holder's readers"
        );
        assert!(
            !unnamed.is_published(),
            "code whose chain names no subject retires at any prototype's layout change"
        );
        note_layout_change(ShapeId::from_raw(9));
        assert!(
            !code.is_published(),
            "the holder's own layout change retires its readers"
        );
    }
}
