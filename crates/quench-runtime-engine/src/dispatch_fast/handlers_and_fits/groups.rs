//! The handler groups `other_handler` chains, by the record families they serve. Each group keeps
//! `other_handler`'s arm order: the first group that names an opcode decides it.
use super::*;

/// The handlers of field and property records and of private elements, and of a raising record
/// and a derived constructor's `this` binding.
pub(super) const fn record_handler<const TYPED: bool>(opcode: Op) -> Option<LaneRow> {
    match opcode {
        // A raising record unwinds in the lane where a handler takes it (`handler_edges::throw_record`).
        _ if opcode.raises() => Some(lane_row!(handler_edges::throw_record)),
        // A derived constructor's `this` binding in its own frame (`derived_frames`).
        _ if opcode.binds_this() => Some(lane_row!(derived_frames::bind_this_in_frame)),
        _ if quench_runtime::staged::field_read_family(opcode) => {
            Some(lane_row!(row_get_field_first))
        }
        _ if opcode.field_store().is_some() => match opcode.field_store() {
            Some(store) => Some(field_store_row(store, TYPED)),
            None => None,
        },
        _ if quench_runtime::staged::property_record_family(opcode) => Some(
            lane_row!(protocol_row; quench_runtime::bytecode::PROPERTY_RECORD_DEFINE as u16, ACC_NONE, protocol_family::PRIVATE | protocol_misses::private::DEFINE_PROPERTY_RECORD as u16),
        ),
        _ if quench_runtime::staged::field_definition_family(opcode) => Some(
            lane_row!(protocol_row; quench_runtime::bytecode::FIELD_DEFINE as u16, ACC_NONE, protocol_family::PRIVATE | protocol_misses::private::DEFINE_FIELD as u16),
        ),
        _ if private_element_handler(opcode).is_some() => private_element_handler(opcode),
        _ => None,
    }
}

/// The handlers of copied data properties and of the element reads and writes, and the lane's
/// generic step for the records that take it.
pub(super) const fn element_and_step_handler<const TYPED: bool>(opcode: Op) -> Option<LaneRow> {
    match opcode {
        _ if quench_runtime::staged::copy_properties_family(opcode) => Some(
            lane_row!(protocol_row; quench_runtime::bytecode::COPY_DATA_PROPERTIES as u16, ACC_NONE, protocol_family::PRIVATE | protocol_misses::private::COPY_DATA_PROPERTIES as u16),
        ),
        _ if opcode.steps_in_lane() => Some(lane_row!(general_step_in_lane)),
        _ if quench_runtime::staged::element_read_family(opcode) => {
            Some(element_protocol_row(true, TYPED))
        }
        _ if quench_runtime::staged::element_write_family(opcode) => {
            Some(element_protocol_row(false, TYPED))
        }
        _ => None,
    }
}

/// The protocol row a keyed read (`read`) or write record is installed with, until a loop's proof of
/// its base's storage gives it the proved row (`proved_row`).
pub(crate) const fn element_protocol_row(read: bool, typed: bool) -> LaneRow {
    match (read, typed) {
        (true, false) => lane_row!(protocol_row; ELEMENT_READ, ACC_NONE, protocol_family::ELEMENT | protocol_misses::element::GET_INDEX as u16),
        (true, true) => lane_row!(protocol_row; ELEMENT_READ, ACC_NONE, protocol_family::ELEMENT | protocol_misses::element::GET_INDEX_TYPED as u16),
        (false, false) => lane_row!(protocol_row; ELEMENT_WRITE, ACC_NONE, protocol_family::ELEMENT | protocol_misses::element::SET_INDEX as u16),
        (false, true) => lane_row!(protocol_row; ELEMENT_WRITE, ACC_NONE, protocol_family::ELEMENT | protocol_misses::element::SET_INDEX_TYPED as u16),
    }
}

/// The handlers of calls (known, script, array and spread forms) and of `delete`.
pub(super) const fn call_and_delete_handler(opcode: Op) -> Option<LaneRow> {
    match opcode {
        _ if quench_runtime::staged::known_call_family(opcode) => Some(known_call_handler()),
        _ if quench_runtime::staged::call_family(opcode) => {
            Some(script_call_row(ANY_ARGC, false, false))
        }
        _ if quench_runtime::staged::call_array_family(opcode) => Some(
            lane_row!(protocol_row; quench_runtime::bytecode::CALL_ARRAY as u16, ACC_NONE, protocol_family::NATIVE_CALL | protocol_misses::native_call::CALL_ARRAY as u16),
        ),
        _ if quench_runtime::staged::call_spread_family(opcode) => Some(
            lane_row!(protocol_row; quench_runtime::bytecode::CALL_SPREAD as u16, ACC_NONE, protocol_family::NATIVE_CALL | protocol_misses::native_call::CALL_SPREAD as u16),
        ),
        _ if quench_runtime::staged::delete_family(opcode) => Some(
            lane_row!(protocol_row; quench_runtime::bytecode::DELETE_ROW as u16, ACC_NONE, protocol_family::ELEMENT | protocol_misses::element::DELETE as u16),
        ),
        _ => None,
    }
}

/// The handlers of constructions, forwarded calls, returns and generator suspensions.
pub(super) const fn construction_and_return_handler(opcode: Op) -> Option<LaneRow> {
    match opcode {
        _ if quench_runtime::staged::construction_family(opcode) => Some(protocol_handler::<
            { quench_runtime::bytecode::CONSTRUCT_ROW as u16 },
            ACC_NONE,
            { protocol_family::CONSTRUCT | protocol_misses::construct::SCRIPT_CONSTRUCT as u16 },
        >()),
        _ if quench_runtime::staged::forwarded_call_family(opcode) => Some(lane_row!(protocol_row;
            quench_runtime::bytecode::FORWARDED_CALL as u16,
            ACC_NONE,
            protocol_family::ENTRY | protocol_misses::entry::FORWARD_CALL as u16
        )),
        _ if quench_runtime::staged::return_family(opcode) => Some(return_row!(
            quench_runtime::bytecode::RETURN_ROW,
            returning_code(RETURN_KIND, NOT_LEAF)
        )),
        _ if generator_yields::suspend_handler(opcode).is_some() => {
            generator_yields::suspend_handler(opcode)
        }
        _ => None,
    }
}
