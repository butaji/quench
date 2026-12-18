use super::PropertyKey;
use crate::bytecode::Atom;
use crate::value::Value;

#[test]
fn namespaces_do_not_alias() {
    let atom = Atom::from_raw(7);
    assert_ne!(
        PropertyKey::string(atom),
        PropertyKey::private(Value::NULL, atom)
    );
    assert_ne!(
        PropertyKey::symbol(Value::number(7.0)),
        PropertyKey::string(atom)
    );
}

#[test]
fn only_symbol_keys_project_back_to_values() {
    let symbol = Value::number(3.0);
    assert_eq!(PropertyKey::symbol(symbol).symbol_value(), Some(symbol));
    assert_eq!(PropertyKey::string(Atom::from_raw(3)).symbol_value(), None);
}
