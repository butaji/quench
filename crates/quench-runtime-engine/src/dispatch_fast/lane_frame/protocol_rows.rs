//! Protocol rows: the miss families of protocol records, and the protocol row handler.

use super::*;

/// The protocol miss families (`protocol_row`'s `MISS`, high byte): each family's code, its table of
/// miss bodies (`*_miss_of`, by the low byte's static parameters), and the `protocol_miss` match that
/// dispatches a record to its family's table, with the general step for an unknown family.
macro_rules! protocol_families {
    ($( $(#[$doc:meta])* $family:ident = $code:expr => $miss_of:path ;)*) => {
        /// The families of protocol miss codes. The high byte of a code is its family, and the low byte
        /// carries the family's own static parameters (an argument count, a leaf form, a plain bit), which
        /// the family's `*_miss_of` table turns into the instantiation the record had.
        pub(crate) mod protocol_family {
            /// The family bits of a miss (its high byte), and its parameter bits (its low byte).
            const FAMILY_MASK: u16 = 0xff00;
            const PARAMETER_MASK: u16 = 0xff;

            $( $(#[$doc])* pub(crate) const $family: u16 = ($code) << 8; )*

            /// The family of `miss`.
            pub(crate) const fn of(miss: u16) -> u16 {
                miss & FAMILY_MASK
            }
            /// The family's static parameters in `miss`.
            pub(crate) const fn parameters(miss: u16) -> u8 {
                (miss & PARAMETER_MASK) as u8
            }
        }

        /// The body that completes protocol record `miss` (`protocol_row`) when its row leaves the record
        /// unresolved: the one place a former hand handler's body remains, named `x_miss`. Each family's
        /// table maps its parameters to the instantiation the record had.
        pub(crate) const fn protocol_miss(miss: u16) -> LaneRow {
            use protocol_family as F;
            match F::of(miss) {
                $( F::$family => $miss_of(F::parameters(miss)), )*
                _ => lane_row!(general_step_in_lane),
            }
        }
    };
}

protocol_families! {
    /// Keyed reads and writes, deletes and named reads past their rows (`element_miss_of`).
    ELEMENT = 1 => super::super::element_miss_of;
    /// Private names and defined fields (`private_miss_of`).
    PRIVATE = 2 => super::super::protocol_misses::private::private_miss_of;
    /// Script calls (`script_call_miss_of`).
    SCRIPT_CALL = 3 => super::super::script_call_miss_of;
    /// Iterator and generator steps (`iteration_miss_of`).
    ITERATION = 4 => super::super::protocol_misses::iteration::iteration_miss_of;
    /// Native, applied, spread and array calls (`native_call_miss_of`).
    NATIVE_CALL = 5 => super::super::native_call_miss_of;
    /// Loop headers and numeric protocol records (`loop_miss_of`).
    LOOP = 6 => super::super::loop_miss_of;
    /// Constructions (`construct_miss_of`).
    CONSTRUCT = 7 => super::super::construct_miss_of;
    /// Forwarded and kept calls, tier prologues and body entries (`entry_miss_of`).
    ENTRY = 8 => super::super::entry_miss_of;
    /// Returns and returning records (`return_miss_of`).
    RETURN = 9 => super::super::return_miss_of;
    /// Frame calls and memoized script calls (`frame_call_miss_of`).
    FRAME_CALL = 10 => super::super::frame_call_miss_of;
    /// Leaf, Math and builtin native calls (`leaf_call_miss_of`).
    LEAF_CALL = 11 => super::super::leaf_call_miss_of;
}

/// Whether opcode `op`'s protocol row (`protocol_row`) completes no record: its decoder is none of the
/// ones `LaneFields::decode` decodes in a site-less protocol row, so the row leaves at its miss on
/// every record. `Property` protocol records run with no site plan, `Call` uses its own call decoder
/// when `call_form(MISS).is_some()`, and `WasmJump` is dispatched by `jumps.rs`.
pub(crate) const fn protocol_row_declines(op: Op) -> bool {
    use quench_runtime::bytecode::Decoder as D;
    match op.staged() {
        Some(
            D::Flow
            | D::CountedLoop
            | D::Local
            | D::Value
            | D::Generic
            | D::WasmInt
            | D::Names
            | D::Element
            | D::WasmFloat
            | D::WasmState
            | D::WasmMemory
            | D::WasmVector
            | D::Literal
            | D::Lane
            | D::Proved,
        ) => false,
        Some(D::Property | D::Call | D::WasmJump) | None => true,
    }
}

/// The row a protocol record of opcode `OP` at miss `MISS` is installed with: `protocol_row`, or, where
/// the row declines every record (`protocol_row_declines`), the record's protocol miss body itself, so the
/// record skips the row's decode and its tail call.
pub(crate) const fn protocol_handler<const OP: u16, const ACC: u8, const MISS: u16>() -> LaneRow {
    // A plain or leaf script call's row runs its call hooks (`call_form`), whatever its decoder.
    if protocol_row_declines(LaneFields::<OP>::OPCODE) && call_form(MISS).is_none() {
        protocol_miss(MISS)
    } else {
        lane_row!(protocol_row; OP, ACC, MISS)
    }
}

/// Whether `miss` only runs in JavaScript/Lua script views (never Wasm linear memory),
/// so `view.memory.bytes` already holds the running `LaneContext`.
pub(crate) const fn is_script_protocol_miss(miss: u16) -> bool {
    use super::super::protocol_misses::element::{GET_INDEX_TYPED, SET_INDEX_TYPED};
    call_form(miss).is_some()
        || return_form(miss).is_some()
        || miss == (protocol_family::ELEMENT | GET_INDEX_TYPED as u16)
        || miss == (protocol_family::ELEMENT | SET_INDEX_TYPED as u16)
}

sharded_handler! { view_handler, protocol_row_shards, protocol_row_handler, [OP];
    /// The lane handler of a protocol record (a call, a construction, a return, an iterator or
    /// generator step, a frame or tier protocol record), generated from its staged row as
    /// `generated_row` is but with no site plan: the record decodes by its opcode's decoder, the row
    /// steps on `Concrete` over the lane's frame (`CallFrame`), and the step picks the
    /// continuation. What the lane frame does not answer leaves unresolved to the record's
    /// protocol body (`protocol_miss(MISS)`), so the body is the row's miss arm, never the record's
    /// handler. An opcode with no staged decoder decodes to nothing and takes that arm directly
    /// until its row lands.
    pub(crate) fn protocol_row<OP: u16, ACC: u8, MISS: u16>(cx, r, ip, i, view) {
        let cx: *mut LaneContext = if const { is_script_protocol_miss(MISS) } {
            debug_assert_eq!(cx, context_in_lane(), "a JavaScript view carries its context");
            cx
        } else {
            row_context::<OP>(cx)
        };
        // A plain or leaf script call's row (`call_form`) decodes by the call decoder, which the
        // generic decode (`LaneFields::decode`) leaves out, and steps over a frame whose call hooks make the
        // proved call (`call_frame`, `CallFrame::call_hand_over`).
        if const { call_form(MISS).is_some() } {
            // A call row's records are JavaScript, whose view carries its context (`script_handler!`).
            debug_assert_eq!(view.memory.bytes.cast::<LaneContext>(), context_in_lane(), "a JavaScript view carries its context");
            // The call decoder reads a returning call's flag itself (`Invocation::of`).
            let fields = LaneFields::<OP>(i);
            let decoded = match const { LaneFields::<OP>::OPCODE.staged() } {
                Some(quench_runtime::bytecode::Decoder::Call) =>
                    Operation::decode_call(quench_runtime::staged::Fields::wide(fields), quench_runtime::staged::DecodeContext::EMPTY),
                _ => None,
            };
            let Some(operation) = decoded else {
                sibling!(const { protocol_miss(MISS) }.dispatch(), r, ip, view)
            };
            let mut stage = read_stage(cx);
            let mut frame = call_frame::<OP, ACC, MISS>(cx, r, ip, i, view);
            // The call decoder makes a call site, or for a `super(...)` construction a spread call: only a
            // construction's row keeps more than the call arm of the step (every arm was ~10 KB per instance).
            let step = if const { quench_runtime::staged::constructs(LaneFields::<OP>::OPCODE) } {
                quench_runtime::staged::step(&mut stage, &mut frame, operation)
            } else {
                quench_runtime::staged::step_of::<quench_runtime::staged::op_kind::kind_types::Call_, _, _>(&mut stage, &mut frame, operation)
            };
            match step {
                Step::Value(value) => {
                    r.set(Register::from_raw(i.a), Value::from_bits(value));
                    next!(cx, r, following(ip), Carried::script_in(cx, view))
                }
                Step::Control(LaneControl::Edge(Edge::Following)) => next!(cx, r, following(ip), Carried::script_in(cx, view)),
                // The frame activated the callee (`CallFrame::call_hand_over`): its first record, as the
                // proved handlers continue (`script_call_prove_miss`, `script_call_leaf_prove_miss`).
                Step::Control(LaneControl::Resumed(resumed)) => resume!(cx, resumed),
                Step::Control(_) | Step::Unresolved => sibling!(const { protocol_miss(MISS) }.dispatch(), r, ip, view),
            }
        }
        // A record whose result carries flags is its miss's (`returning_row` completes a return).
        if const { LaneFields::<OP>::OPCODE.result_layout().allowed_flags() != 0 } && i.a > quench_runtime::bytecode::REGISTER_MASK {
            sibling!(const { protocol_miss(MISS) }.dispatch(), r, ip, view)
        }
        let fields = LaneFields::<OP>(i);
        let Some(operation) = fields.decode() else {
            sibling!(const { protocol_miss(MISS) }.dispatch(), r, ip, view)
        };
        let step = if const { literal_row(LaneFields::<OP>::OPCODE) } {
            literal_step::<OP, ACC, FLAG_UNREAD>(cx, r, ip, view, operation)
        } else if const { element_row(LaneFields::<OP>::OPCODE) } {
            operator_frame::<OP, ACC>(cx, r, ip, view, false).step_element(operation)
        } else {
            let mut frame = row_frame::<OP, ACC, FLAG_UNREAD>(cx, r, ip, i, view);
            if let Some(leaf) = const { return_form(MISS) } {
                frame.returns = Some((cx, leaf));
            }
            step_row::<OP, _>(&mut read_stage(cx), &mut frame, operation)
        };
        match step {
            Step::Value(value) => {
                if const { !quench_runtime::staged::row_writes_result(LaneFields::<OP>::OPCODE) } {
                    r.set(Register::from_raw(i.a), Value::from_bits(value));
                }
                next!(cx, r, following(ip), Carried::script_in(cx, view))
            }
            Step::Control(LaneControl::Edge(Edge::Following)) => next!(cx, r, following(ip), Carried::script_in(cx, view)),
            // A row that suspended or completed its activation ends the run.
            Step::Control(LaneControl::Edge(Edge::Leave)) => return exit(cx, LaneExit::At((ip) as usize)),
            // A transfer resumes the register file the frame switched to.
            Step::Control(LaneControl::Resumed(resumed)) => resume!(cx, resumed),
            Step::Control(_) | Step::Unresolved => sibling!(const { protocol_miss(MISS) }.dispatch(), r, ip, view),
        }
    }
}
