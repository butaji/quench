//! Protocol misses of frame calls and memoized script calls (`protocol_family::FRAME_CALL`).

use super::super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::FRAME_CALL | parameters })`). A memoized script
/// call (the plain call row) takes its memo shape (`MEMO_FIELD` .. `MEMO_FORWARD | MEMO_NESTED`) as its
/// parameters, which are the codes `script_call_memo_handler` installs.
pub(crate) const fn frame_call_miss_of(parameters: u8) -> LaneRow {
    match parameters {
        _ if parameters == MEMO_FIELD => lane_row!(script_call_memo_miss::<MEMO_FIELD>; MEMO_FIELD),
        _ if parameters == MEMO_ELEMENT => lane_row!(script_call_memo_miss::<MEMO_ELEMENT>; MEMO_ELEMENT),
        _ if parameters == MEMO_LENGTH => lane_row!(script_call_memo_miss::<MEMO_LENGTH>; MEMO_LENGTH),
        _ if parameters == MEMO_NESTED => lane_row!(script_call_memo_miss::<MEMO_NESTED>; MEMO_NESTED),
        _ if parameters == MEMO_FORWARD | MEMO_FIELD => {
            lane_row!(script_call_memo_miss::<{ MEMO_FORWARD | MEMO_FIELD }>; MEMO_FORWARD | MEMO_FIELD)
        }
        _ if parameters == MEMO_FORWARD | MEMO_ELEMENT => {
            lane_row!(script_call_memo_miss::<{ MEMO_FORWARD | MEMO_ELEMENT }>; MEMO_FORWARD | MEMO_ELEMENT)
        }
        _ if parameters == MEMO_FORWARD | MEMO_LENGTH => {
            lane_row!(script_call_memo_miss::<{ MEMO_FORWARD | MEMO_LENGTH }>; MEMO_FORWARD | MEMO_LENGTH)
        }
        _ if parameters == MEMO_FORWARD | MEMO_NESTED => {
            lane_row!(script_call_memo_miss::<{ MEMO_FORWARD | MEMO_NESTED }>; MEMO_FORWARD | MEMO_NESTED)
        }
        _ => lane_row!(general_step_in_lane),
    }
}
