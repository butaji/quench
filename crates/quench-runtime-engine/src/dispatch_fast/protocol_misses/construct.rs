//! Protocol misses of constructions (`protocol_family::CONSTRUCT`).

use super::super::*;

miss_table! { fn construct_miss_of {
    /// `new C(...)` of a frameless target, the first record the construction runs (`script_construct_miss`).
    SCRIPT_CONSTRUCT = 0 => lane_row!(super::super::script_construct_miss),
    /// A planned construction whose record completes its result in place (`planned_construct_miss`).
    PLANNED_CONSTRUCT = 1 => lane_row!(super::super::planned_construct_miss),
    /// A planned construction whose result is returned (`planned_construct_returned_miss`).
    PLANNED_CONSTRUCT_RETURNED = 2 => lane_row!(super::super::planned_construct_returned_miss),
    /// A construction of a target that keeps its passed values (`script_construct_keeping_miss`).
    SCRIPT_CONSTRUCT_KEEPING = 3 => lane_row!(super::super::script_construct_keeping_miss),
    /// A construction linked to a native constructor (`native_construct_linked_miss`).
    NATIVE_CONSTRUCT = 4 => lane_row!(super::super::native_construct_linked_miss),
} }
