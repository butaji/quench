use super::*;
use crate::vm::wtf16::JsString;

#[test]
fn forgetting_a_weak_spelling_preserves_its_kept_replacement() {
    let mut heap = Heap::new();
    let atom = Atom::from_raw(31);
    let weak = heap.alloc_string(JsString::from_text("shared name"));
    let kept = heap.alloc_string(JsString::from_text("shared name"));
    heap.record_string_atom(weak, atom);
    assert_eq!(heap.atom_string(atom, false), Some(weak));
    heap.register_string_atom(kept, atom, true);
    heap.record_string_atom(weak, atom);
    heap.string_atoms.forget(weak.direct_string_index().unwrap());
    assert_eq!(heap.string_atom(weak), None);
    assert_eq!(heap.string_atom(kept), Some(atom));
    assert_eq!(heap.atom_string(atom, false), Some(kept));
    assert_eq!(heap.kept_atom_strings().collect::<Vec<_>>(), [(atom, kept)]);
}

#[test]
fn promotion_is_idempotent_and_reset_clears_both_directions() {
    let mut heap = Heap::new();
    let atom = Atom::from_raw(0);
    let value = heap.alloc_string(JsString::from_text("first name"));
    heap.record_string_atom(value, atom);
    assert!(heap.kept_atom_strings().next().is_none());
    for _ in 0..2 {
        assert_eq!(heap.atom_string(atom, true), Some(value));
    }
    assert_eq!(heap.string_atoms.young_kept.borrow().as_slice(), &[atom]);
    heap.clear_string_atoms();
    assert!(heap.string_atoms.young_kept.borrow().is_empty());
    assert_eq!(heap.string_atom(value), None);
    assert_eq!(heap.atom_string(atom, false), None);
}
