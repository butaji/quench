//! Protocol misses of generator resumes and suspensions (`protocol_family::GENERATOR`).

use super::super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::GENERATOR | parameters })`).
pub(crate) const fn generator_miss_of(parameters: u8) -> Handler {
    match parameters {
        _ => general_step_in_lane,
    }
}
