//! Protocol rows: the miss families of protocol records, and the protocol row handler.

use super::*;

/// Protocol miss families (`protocol_row`'s `MISS`, high byte): which body completes a
/// protocol record the lane frame does not answer. The low byte carries the family's own
/// static parameters (an argument count, a leaf form, a plain bit), which its `*_miss_of`
/// table turns into the instantiation the record had.
pub(crate) mod protocol_family {
    /// The family bits of a miss (its high byte), and its parameter bits (its low byte).
    const FAMILY_MASK: u16 = 0xff00;
    const PARAMETER_MASK: u16 = 0xff;

    /// Keyed reads and writes, deletes and named reads past their rows (`element_miss_of`).
    pub(crate) const ELEMENT: u16 = 1 << 8;
    /// Private names and defined fields (the general step).
    pub(crate) const PRIVATE: u16 = 2 << 8;
    /// Script calls (`script_call_miss_of`).
    pub(crate) const SCRIPT_CALL: u16 = 3 << 8;
    /// Iterator and generator steps (`iteration_miss_of`).
    pub(crate) const ITERATION: u16 = 4 << 8;
    /// Native, applied, spread and array calls (`native_call_miss_of`).
    pub(crate) const NATIVE_CALL: u16 = 5 << 8;
    /// Loop headers and numeric protocol records (`loop_miss_of`).
    pub(crate) const LOOP: u16 = 6 << 8;
    /// Constructions (`construct_miss_of`).
    pub(crate) const CONSTRUCT: u16 = 7 << 8;
    /// Forwarded and kept calls, tier prologues and body entries (`entry_miss_of`).
    pub(crate) const ENTRY: u16 = 8 << 8;
    /// Returns and returning records (`return_miss_of`).
    pub(crate) const RETURN: u16 = 9 << 8;
    /// Frame calls and memoized script calls (`frame_call_miss_of`).
    pub(crate) const FRAME_CALL: u16 = 10 << 8;
    /// Leaf, Math and builtin native calls (`leaf_call_miss_of`).
    pub(crate) const LEAF_CALL: u16 = 11 << 8;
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
pub(crate) const fn protocol_miss(miss: u16) -> Handler {
    use protocol_family as F;
    match F::of(miss) {
        F::ELEMENT => super::super::element_miss_of(F::parameters(miss)),
        F::SCRIPT_CALL => super::super::script_call_miss_of(F::parameters(miss)),
        F::NATIVE_CALL => super::super::native_call_miss_of(F::parameters(miss)),
        F::LOOP => super::super::loop_miss_of(F::parameters(miss)),
        F::CONSTRUCT => super::super::construct_miss_of(F::parameters(miss)),
        F::ENTRY => super::super::entry_miss_of(F::parameters(miss)),
        _ => later_protocol_miss(miss),
    }
}

/// The families of `protocol_miss` past its first arms, which it hands on unchanged.
pub(super) const fn later_protocol_miss(miss: u16) -> Handler {
    use protocol_family as F;
    match F::of(miss) {
        F::RETURN => super::super::return_miss_of(F::parameters(miss)),
        F::FRAME_CALL => super::super::frame_call_miss_of(F::parameters(miss)),
        F::LEAF_CALL => super::super::leaf_call_miss_of(F::parameters(miss)),
        F::ITERATION => {
            super::super::protocol_misses::iteration::iteration_miss_of(F::parameters(miss))
        }
        F::PRIVATE => super::super::protocol_misses::private::private_miss_of(F::parameters(miss)),
        _ => general_step_in_lane,
    }
}

/// Whether opcode `op`'s protocol row (`protocol_row`) completes no record: its decoder is none of the
/// ones `row_decode!` decodes (a call's, a named read's, or no staged decoder at all), so the row
/// decodes to nothing and leaves at its miss on every record. Keep this list in step with `row_decode!`.  // AUDIT(TOD-2539 #22) open work order (do it, then delete this comment; never delete it unfixed): Property and Call are absent from this list; confirm intent, then derive the list from the staged Decoder table.
pub(crate) const fn protocol_row_declines(op: Op) -> bool {
    !matches!(
        op.staged(),
        Some(
            quench_runtime::bytecode::Decoder::Flow
                | quench_runtime::bytecode::Decoder::Local
                | quench_runtime::bytecode::Decoder::Value
                | quench_runtime::bytecode::Decoder::Generic
                | quench_runtime::bytecode::Decoder::WasmInt
                | quench_runtime::bytecode::Decoder::Names
                | quench_runtime::bytecode::Decoder::Element
                | quench_runtime::bytecode::Decoder::WasmFloat
                | quench_runtime::bytecode::Decoder::WasmState
                | quench_runtime::bytecode::Decoder::WasmMemory
                | quench_runtime::bytecode::Decoder::WasmVector
                | quench_runtime::bytecode::Decoder::Literal
                | quench_runtime::bytecode::Decoder::Lane
                | quench_runtime::bytecode::Decoder::Proved
        )
    )
}

/// The handler a protocol record of opcode `OP` at miss `MISS` is installed with: `protocol_row`, or, where
/// the row declines every record (`protocol_row_declines`), the record's protocol miss body itself, so the
/// record skips the row's decode and its tail call.
pub(crate) const fn protocol_handler<const OP: u16, const ACC: u8, const MISS: u16>() -> Handler {
    // A plain or leaf script call's row runs its call hooks (`call_form`), whatever its decoder.
    if protocol_row_declines(LaneFields::<OP>::OPCODE) && call_form(MISS).is_none() {
        protocol_miss(MISS)
    } else {
        protocol_row!(OP, ACC, MISS) as Handler
    }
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
        let cx: *mut LaneContext = row_context::<OP>(cx);
        // A plain or leaf script call's row (`call_form`) decodes by the call decoder, which the
        // generic decode (`row_decode!`) leaves out, and steps over a frame whose call hooks make the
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
                sibling!(const { protocol_miss(MISS) }, r, ip, view)
            };
            let mut stage = Concrete::new(std::ptr::null());
            let mut frame = call_frame::<OP, ACC, MISS>(cx, r, ip, i, view);
            // The call decoder makes a call site, or for a `super(...)` construction a spread call: only a
            // construction's row keeps more than the call arm of the step (every arm was ~10 KB per instance).
            let step = if const { quench_runtime::staged::constructs(LaneFields::<OP>::OPCODE) } {
                quench_runtime::staged::step(&mut stage, &mut frame, operation)
            } else {
                quench_runtime::staged::step_of::<{ quench_runtime::staged::op_kind::CALL }, _, _>(&mut stage, &mut frame, operation)
            };
            match step {
                Step::Value(value) => {
                    r.set(i.a, Value::from_bits(value));
                    next!(cx, r, following(ip), Carried::script_in(cx, view))
                }
                Step::Control(LaneControl::Edge(Edge::Following)) => next!(cx, r, following(ip), Carried::script_in(cx, view)),
                // The frame activated the callee (`CallFrame::call_hand_over`): its first record, as the
                // proved handlers continue (`script_call_prove_miss`, `script_call_leaf_prove_miss`).
                Step::Control(LaneControl::Resumed(resumed)) => resume!(cx, resumed),
                Step::Control(_) | Step::Unresolved => sibling!(const { protocol_miss(MISS) }, r, ip, view),
            }
        }
        // A record whose result carries flags is its miss's (`returning_row` completes a return).
        if const { LaneFields::<OP>::OPCODE.result_layout().allowed_flags() != 0 } && i.a > quench_runtime::bytecode::REGISTER_MASK {
            sibling!(const { protocol_miss(MISS) }, r, ip, view)
        }
        let fields = LaneFields::<OP>(i);
        let Some(operation) = row_decode!(OP, FLAG_UNREAD, fields) else {
            sibling!(const { protocol_miss(MISS) }, r, ip, view)
        };
        let step = if const { literal_row(LaneFields::<OP>::OPCODE) } {
            literal_step::<OP, ACC, FLAG_UNREAD>(cx, r, ip, view, operation)
        } else if const { element_read_row(LaneFields::<OP>::OPCODE) } {
            operator_frame::<OP, ACC>(cx, r, ip, view, false).step_element(operation)
        } else {
            let mut frame = row_frame::<OP, ACC, FLAG_UNREAD>(cx, r, ip, i, view);
            if let Some(leaf) = const { return_form(MISS) } {
                frame.returns = Some((cx, leaf));
            }
            row_step!(LaneFields::<OP>::OPCODE, &mut Concrete::new(std::ptr::null()), &mut frame, operation)
        };
        match step {
            Step::Value(value) => {
                if const { !quench_runtime::staged::row_writes_result(LaneFields::<OP>::OPCODE) } {
                    r.set(i.a, Value::from_bits(value));
                }
                next!(cx, r, following(ip), Carried::script_in(cx, view))
            }
            Step::Control(LaneControl::Edge(Edge::Following)) => next!(cx, r, following(ip), Carried::script_in(cx, view)),
            // A row that suspended or completed its activation ends the run.
            Step::Control(LaneControl::Edge(Edge::Leave)) => return exit(ip),
            // A transfer resumes the register file the frame switched to.
            Step::Control(LaneControl::Resumed(resumed)) => resume!(cx, resumed),
            Step::Control(_) | Step::Unresolved => sibling!(const { protocol_miss(MISS) }, r, ip, view),
        }
    }
}
