use super::*;
use crate::compiled::Analysis;

impl Analysis<'_> {
    /// The kind of a `Test` result: an `i32` for the plain test, a reference for a cast or descriptor test.
    pub(super) fn test_result(instruction: WideInstruction) -> Kind {
        if GcStep::of(instruction.op())
            == Some(GcStep::Test {
                cast: false,
                descriptor: false,
            })
        {
            Kind::I32
        } else {
            Kind::Reference
        }
    }
}
