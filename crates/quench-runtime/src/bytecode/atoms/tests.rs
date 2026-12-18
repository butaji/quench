use super::*;

#[test]
fn default_atom_table_is_the_static_prefix() {
    let table = AtomTable::default();
    let static_names = AtomTable::static_names();
    assert_eq!(table.len(), static_names.len());
    assert!(table.iter().eq(static_names.iter()));
}

#[test]
fn namespace_prefix_proof_follows_shared_storage_but_not_foreign_appends() {
    let base = AtomTable::from_rcs(&[Rc::from("alpha"), Rc::from("beta")]);
    let current = Rc::new(AtomSequence::new(base.clone()));
    let source = Rc::new(AtomSequence::new(base.clone()));
    assert!(current.proves_prefix(&base));
    assert!(current.proves_prefix(&AtomTable::shared(source.clone(), 1)));
    current.append(JsString::from_text("current"));
    source.append(JsString::from_text("foreign"));
    assert!(current.proves_prefix(&AtomTable::shared(current.clone(), 3)));
    assert!(current.proves_prefix(&AtomTable::shared(source.clone(), 2)));
    assert!(!current.proves_prefix(&AtomTable::shared(source, 3)));
    let independent = AtomTable::from_rcs(&[Rc::from("alpha"), Rc::from("beta")]);
    assert!(!current.proves_prefix(&independent));
}

#[test]
fn packed_atoms_preserve_empty_and_unicode_boundaries() {
    let values = [Rc::from("alpha"), Rc::from(""), Rc::from("λ")];
    let table = AtomTable::from_rcs(&values);
    assert_eq!(table.iter().collect::<Vec<_>>(), ["alpha", "", "λ"]);
    let cloned = table;
    assert_eq!(&cloned[2], "λ");
}

#[test]
fn extensions_freeze_their_shared_prefix_length() {
    let sequence = Rc::new(AtomSequence::new(AtomTable::empty()));
    sequence.append(JsString::from_text("a"));
    let source = AtomTable::shared(sequence.clone(), 1);
    let extended = AtomTable::extended(source.clone(), &[Rc::from("b")]);
    let nested = AtomTable::extended(extended.clone(), &[Rc::from("c"), Rc::from("")]);
    sequence.append(JsString::from_text("later"));
    source.extend_shared(2);
    assert_eq!(source.len(), 2);
    assert_eq!(extended.len(), 2);
    assert_eq!(extended.iter().collect::<Vec<_>>(), ["a", "b"]);
    assert_eq!(nested.len(), 4);
    assert_eq!(nested.iter().collect::<Vec<_>>(), ["a", "b", "c", ""]);
    assert_eq!(nested.get(4), None);
}

#[test]
fn shared_prefixes_keep_names_across_appends() {
    let sequence = Rc::new(AtomSequence::new(AtomTable::from_rcs(&[Rc::from("base")])));
    sequence.append(JsString::from_text("first"));
    let prefix = AtomTable::shared(sequence.clone(), 2);
    let first = &prefix[1];
    for index in 0..64 {
        sequence.append(JsString::from_text(&format!("later{index}")));
    }
    assert_eq!(first, "first");
    assert_eq!(prefix.iter().collect::<Vec<_>>(), ["base", "first"]);
    assert_eq!(&AtomTable::shared(sequence, 66)[65], "later63");
}
