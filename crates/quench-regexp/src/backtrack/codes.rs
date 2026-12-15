//! The codes a regexp row names for an assertion and a repeat's shape: the one definition the stitch planner
//! (`quench-compiled`'s `regexp_native`) and the stencil crate read. No dependencies, so the stencil crate mounts
//! this file (`quench-bjit/stencils/regexp_layout.rs`, `regexp_stage.rs`) as well as quench-regexp does.

/// The codes of the assertions, in `Assertion`'s order: `Start` and `End` are the first two.
pub const ASSERTION_START: u8 = 0;
pub const ASSERTION_END: u8 = 1;
pub const ASSERTION_START_BUFFER: u8 = 2;
pub const ASSERTION_END_BUFFER: u8 = 3;
pub const ASSERTION_END_BUFFER_OPTIONAL_NEWLINE: u8 = 4;
pub const ASSERTION_BOUNDARY: u8 = 5;
pub const ASSERTION_NON_BOUNDARY: u8 = 6;

/// The shapes of a repeat: lazy, greedy, and greedy and atomic (greedy in bit 0, atomic in bit 1).
pub const REPEAT_SHAPE_LAZY: u8 = 0;
pub const REPEAT_SHAPE_GREEDY: u8 = 1;
pub const REPEAT_SHAPE_GREEDY_ATOMIC: u8 = 3;

/// The shape code of a repeat: lazy, greedy, or greedy and atomic.
pub const fn repeat_shape(greedy: bool, atomic: bool) -> u8 {
    if !greedy {
        REPEAT_SHAPE_LAZY
    } else if atomic {
        REPEAT_SHAPE_GREEDY_ATOMIC
    } else {
        REPEAT_SHAPE_GREEDY
    }
}
