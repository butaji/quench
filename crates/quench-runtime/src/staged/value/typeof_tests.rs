use super::*;
use crate::Value;
use crate::bytecode::TYPEOF_NAMES;

/// The tag classes answer the index of their `typeof` name; a heap value or an internal marker has none.
#[test]
fn the_tag_classes_name_their_typeof_index() {
    let named =
        |value: Value| concrete_immediate_typeof_index(value).map(|index| TYPEOF_NAMES[index]);
    assert_eq!(named(Value::UNDEFINED), Some("undefined"));
    assert_eq!(named(Value::DELETED), Some("undefined"));
    assert_eq!(named(Value::NULL), Some("object"));
    assert_eq!(
        [named(Value::TRUE), named(Value::FALSE)],
        [Some("boolean"); 2]
    );
    assert_eq!(
        [
            named(Value::integer(-3)),
            named(Value::number(2.5)),
            named(Value::number(f64::NAN))
        ],
        [Some("number"); 3]
    );
    assert_eq!(TYPEOF_NAMES[TYPEOF_UNDEFINED as usize], "undefined");
    assert_eq!(TYPEOF_NAMES[TYPEOF_OBJECT as usize], "object");
    assert_eq!(TYPEOF_NAMES[TYPEOF_BOOLEAN as usize], "boolean");
    assert_eq!(TYPEOF_NAMES[TYPEOF_NUMBER as usize], "number");
}
