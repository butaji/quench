use super::*;
use crate::vm::wtf16::{Units, str_text_hash};

#[test]
fn every_static_name_is_unique_ascii_and_found_at_its_position() {
    for (id, name) in NAMES.iter().enumerate() {
        assert!(name.is_ascii(), "{name:?} is ASCII");
        assert_eq!(find_str(name), Some(Atom::from_raw(id as u32)), "{name:?} finds itself");
        assert_eq!(NAMES.iter().filter(|other| *other == name).count(), 1, "{name:?} is unique");
    }
}

#[test]
fn compile_time_atoms_resolve_to_table_positions() {
    assert_eq!(atom("prototype"), find_str("prototype").unwrap());
    assert_eq!(atom(""), Atom::from_raw(0));
}

#[test]
fn static_hashes_equal_the_runtime_text_hash() {
    for name in NAMES {
        assert_eq!(ascii_text_hash(name.as_bytes()), str_text_hash(name));
        assert_eq!(Units::Ascii(name.as_bytes()).text_hash(), str_text_hash(name));
    }
}

#[test]
fn no_static_name_is_an_array_index_or_numeric_key_but_nan_and_infinity() {
    for name in NAMES {
        let numeric = matches!(name, "NaN" | "Infinity");
        let canonical = !matches!(
            crate::vm::Vm::typed_array_index_key(name),
            crate::vm::object_descriptors::TypedArrayIndexKey::NotCanonical
        );
        assert_eq!(canonical, numeric, "{name:?} numeric classification");
        assert!(crate::vm::object_static::array_index(name).is_none(), "{name:?} is no index");
    }
}

#[test]
fn absent_names_have_no_static_atom() {
    assert_eq!(find_str("/tmp/not-a-static-name"), None);
    assert_eq!(find_str("prototypes"), None);
}

#[test]
fn accessor_names_are_static_only_when_spelled_and_never_out_of_range() {
    let size = find_str("size").unwrap();
    assert_eq!(getter_of(size), find_str("get size"));
    assert_eq!(setter_of(size), None);
    // A runtime atom (id past the static list) has no prefixed static form.
    assert_eq!(getter_of(Atom::from_raw(COUNT as u32)), None);
    assert_eq!(setter_of(Atom::from_raw(COUNT as u32)), None);
}
