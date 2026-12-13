//! The staged row macro: `row_step`, which steps an opcode's row or decodes its fields.

/// `staged::step` of opcode `$op`'s row (`staged::row_step`), and decoder dispatch from the same
/// `Decoder` table: each family is an `if const` branch, which rustc compiles only when taken.
/// - `row_step!(decode $op, $flag, $fields)` decodes `$fields` via the opcode's staged `Decoder`;
/// - `row_step!($op, $stage, $frame, $operation)` steps a decoded operation.
macro_rules! row_step {
    (decode $op:ident, $flag:expr, $fields:ident) => {{
        use quench_runtime::bytecode::Decoder as D;
        if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::Flow)) } {
            Operation::decode_flow($fields, quench_runtime::staged::DecodeContext::EMPTY)
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::Local)) } {
            Operation::decode_local(quench_runtime::staged::Fields::wide($fields))
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::Value)) } {
            Operation::decode_value(quench_runtime::staged::Fields::wide($fields))
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::Generic)) } {
            Operation::decode_generic(quench_runtime::staged::Fields::wide($fields))
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::WasmInt)) } {
            Operation::decode_wasm_int(quench_runtime::staged::Fields::wide($fields))
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::WasmJump)) } {
            Operation::decode_wasm_jump(quench_runtime::staged::Fields::wide($fields))
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::Names)) } {
            Operation::decode_names(quench_runtime::staged::Fields::wide($fields))
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::Element)) } {
            Operation::decode_element(quench_runtime::staged::Fields::wide($fields))
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::WasmFloat)) } {
            Operation::decode_wasm_float(quench_runtime::staged::Fields::wide($fields))
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::WasmState)) } {
            Operation::decode_wasm_state($fields, quench_runtime::staged::DecodeContext::EMPTY)
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::WasmMemory)) } {
            Operation::decode_wasm_access($fields, quench_runtime::staged::DecodeContext::EMPTY)
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::WasmVector)) } {
            Operation::decode_wasm_vector($fields, quench_runtime::staged::DecodeContext::EMPTY)
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::Property)) } {
            // A named read, a named store or `delete` (`f5df21c6c1`): without it every GetField row
            // decoded to nothing and left for the general step.
            Operation::decode_property(quench_runtime::staged::Fields::wide($fields))
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::Literal)) } {
            Operation::decode_literal(quench_runtime::staged::Fields::wide($fields), ())
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::Lane)) } {
            Operation::decode_lane(quench_runtime::staged::Fields::wide($fields))
        } else if const { matches!(LaneFields::<$op, $flag>::OPCODE.staged(), Some(D::Proved)) } {
            // A by-name load's proof of its global is the lane's own binding (`row_frame`), so the
            // proof is the unit.
            Operation::decode_load_name(quench_runtime::staged::Fields::wide($fields), ())
        } else {
            None
        }
    }};
    ($op:expr, $stage:expr, $frame:expr, $operation:expr) => {{
        use quench_runtime::staged::RowStep as R;
        if const { matches!(quench_runtime::staged::row_step($op), R::Flow) } { quench_runtime::staged::step_flow($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::Local) } { quench_runtime::staged::step_local($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::Number) } { quench_runtime::staged::step_number($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::Value) } { quench_runtime::staged::step_value($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::Names) } { quench_runtime::staged::step_names($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::Property) } { quench_runtime::staged::step_property($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::Keyed) } { quench_runtime::staged::step_keyed($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::Generic) } { quench_runtime::staged::step_generic($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::Literal) } { quench_runtime::staged::step_literal($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::Arith) } { quench_runtime::staged::step_arith($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::WasmInt) } { quench_runtime::staged::step_wasm_int($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::WasmFloat) } { quench_runtime::staged::step_wasm_float($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::WasmJump) } { quench_runtime::staged::step_wasm_jump($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::WasmState) } { quench_runtime::staged::step_wasm_state($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::WasmMemory) } { quench_runtime::staged::step_wasm_access($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::WasmVector) } { quench_runtime::staged::step_wasm_vector($stage, $frame, $operation) }
        else if const { matches!(quench_runtime::staged::row_step($op), R::Entry) } { quench_runtime::staged::step_entry($stage, $frame, $operation) }
        // An opcode with no family step runs the whole `step` out of line (inlined: 1065 instances, half the crate's code).
        else { quench_runtime::staged::step_out_of_line($stage, $frame, $operation) }
    }};
}
