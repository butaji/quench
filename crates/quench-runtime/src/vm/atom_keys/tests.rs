use crate::Engine;
use crate::test_host::TestHost;
use std::{cell::RefCell, rc::Rc};

#[test]
fn one_atom_sequence_preserves_units_across_growth_and_reset() {
    use crate::bytecode::{Atom, AtomSequence, AtomTable};

    let mut vm = super::Vm::new(TestHost::default());
    let base = AtomTable::extended(
        AtomTable::static_names(),
        &[Rc::from("λ"), Rc::from("7")],
    );
    let first = Atom::from_raw(crate::vm::static_atoms::COUNT as u32);
    vm.reset_atom_index(&base, AtomSequence::FIRST_CHUNK);
    let original = vm.atom.sequence.clone();
    let lone = super::JsString::from_units(&[0xd800]);
    let id = vm.intern_js_atom(&lone);
    let replacement = vm.intern_atom("\u{fffd}");
    assert_ne!(id, replacement);
    let capacity = vm.atoms.capacity();
    for i in 0..=capacity {
        vm.intern_atom(&format!("key{i}"));
    }
    assert!(vm.atoms.capacity() > capacity);
    assert_eq!(vm.lookup_atom("λ"), Some(first));
    assert_eq!(vm.lookup_js_atom(&lone), Some(id));
    assert_eq!(vm.lookup_atom("\u{fffd}"), Some(replacement));
    assert!(vm.atom_value(id).units() == lone.units());

    vm.reset_atom_index(&AtomTable::static_names(), 0);
    assert_eq!(vm.lookup_atom("λ"), None);
    assert_eq!(vm.lookup_js_atom(&lone), None);
    assert_eq!(vm.intern_atom("7"), Atom::from_raw(first.raw() + 1));
    assert_eq!(original.name(crate::vm::static_atoms::COUNT + 1), "7");
}

/// Equal texts held narrow and wide (an ASCII tail sliced from wide text) are one key to an
/// indexed Map and Set, and to an object, whatever storage made them.
#[test]
fn equal_texts_in_any_storage_are_one_key() {
    let source = r#"
      const tail = "a".repeat(100), wide = ("é" + tail).slice(1);
      const m = new Map(), s = new Set(), o = {};
      for (let i = 0; i < 20; i++) { m.set("x" + i, i); s.add("x" + i); }
      m.set(tail, "found"); s.add(tail); o[tail] = "prop";
      print([wide === tail, m.get(wide), s.has(wide), o[wide], m.get("ü" + tail)].join());
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = super::Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "string-keys.js").unwrap())
        .unwrap();
    assert_eq!(output.borrow().as_slice(), ["true,found,true,prop,"]);
}

#[test]
fn similar_short_keys_find_their_atom_in_about_one_comparison() {
    // `d0`..`d255` differ only in late units; a weak hash shares their table control bits.
    let mut vm = super::Vm::new(crate::test_host::TestHost::default());
    let source = "var o = {}; for (var i = 0; i < 256; i++) o['d' + i] = i;";
    vm.execute(&crate::Engine::specialize(source, "keys.js").unwrap())
        .unwrap();
    let mut comparisons = 0;
    for index in 0..256 {
        let name = super::JsString::from_text(&format!("d{index}"));
        let hash = super::Vm::atom_hash_units(name.units());
        let found = vm.find_atom(hash, |atom| {
            comparisons += 1;
            vm.atom_units_equal(atom, name.units())
        });
        assert!(found.is_some(), "d{index} is interned");
    }
    assert!(
        comparisons < 256 * 5 / 4,
        "{comparisons} comparisons for 256 lookups"
    );
}
