//! The value facts: each marker is a `Fact` over the raw word, and its `holds` is the predicate that decides it.
//! The markers and their checks live here, so a core crate names a `Proven<Int32>` and never runs the check.

use quench_rows::binding::Fact;

use crate::predicate;

/// The word is an int32.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Int32;
/// The word is a Number: an int32 or a binary64.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Number;
/// The word is a direct string record (not a rope or heap string).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Str;
/// The word is a direct object-family record that is not callable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Object;
/// The word is a direct function record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Function;

impl Fact for Int32 {
    type Subject = u64;
    fn holds(self, raw: &u64) -> bool {
        predicate::int32(*raw)
    }
}

impl Fact for Number {
    type Subject = u64;
    fn holds(self, raw: &u64) -> bool {
        predicate::number(*raw)
    }
}

impl Fact for Str {
    type Subject = u64;
    fn holds(self, raw: &u64) -> bool {
        predicate::string(*raw)
    }
}

impl Fact for Object {
    type Subject = u64;
    fn holds(self, raw: &u64) -> bool {
        predicate::object(*raw)
    }
}

impl Fact for Function {
    type Subject = u64;
    fn holds(self, raw: &u64) -> bool {
        predicate::function(*raw)
    }
}
