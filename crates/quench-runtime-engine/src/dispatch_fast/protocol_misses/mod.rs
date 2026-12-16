//! The protocol miss tables (`lane_frame::protocol_miss`): per family, the body that completes a
//! protocol record its row leaves unresolved, by the family's static parameters.

/// A family's miss table: each code is a `pub(crate) const` byte, and `$name` maps a record's
/// parameters to the body its code names, the general step for any other parameter.
macro_rules! miss_table {
    (fn $name:ident { $( $(#[$doc:meta])* $code:ident = $value:expr => $row:expr ),* $(,)? }) => {
        $( $(#[$doc])* pub(crate) const $code: u8 = $value; )*
        /// The miss body of a record of this family with static parameters `parameters`.
        pub(crate) const fn $name(parameters: u8) -> LaneRow {
            match parameters {
                $( $code => $row, )*
                _ => lane_row!(general_step_in_lane),
            }
        }
    };
}

pub(crate) mod element;
pub(crate) use element::element_miss_of;
pub(crate) mod private;
pub(crate) mod script_call;
pub(crate) use script_call::script_call_miss_of;
pub(crate) mod iteration;
pub(crate) mod native_call;
pub(crate) use native_call::native_call_miss_of;
pub(crate) mod loops;
pub(crate) use loops::loop_miss_of;
pub(crate) mod construct;
pub(crate) use construct::construct_miss_of;
pub(crate) mod entry;
pub(crate) use entry::entry_miss_of;
pub(crate) mod returns;
pub(crate) use returns::{
    CONSTANT_KIND, RETURN_KIND, operator_leaf_key, operator_return_code, return_miss_of, returning_code,
};
pub(crate) mod frame_call;
pub(crate) use frame_call::frame_call_miss_of;
pub(crate) mod leaf_call;
pub(crate) use leaf_call::{BUILTIN_KIND, MATH_KIND, REFLECT_GET_KIND, leaf_call_miss_of};
