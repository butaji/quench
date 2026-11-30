use super::*;

sharded_handler! { view_handler, row_jump_shards, row_jump_handler, [OP];
    /// The lane handler of every jump `jumps_by_row` admits, generated from its staged row as
    /// `generated_row` is: the record's decoder (flow, or generic for a comparison) reads it, the row
    /// steps on `Concrete` over the lane's frame, and its edge picks the continuation. A jump to
    /// its target runs the lane's jump (`take_jump`), whose backward edge (`BACKWARD`, which the
    /// view fixes per record) is a safepoint. `TEST` (not `NO_LINK`) is a backward jump's `FUSED_TARGET`
    /// target run: its target's `PREFIX` row (or none), then the `COPY` row (or none), then the test `TEST`,
    /// run in this record (`target_run`). Any other `TEST` takes the jump as it always does.
    pub(crate) fn row_jump<OP: u16, BACKWARD: bool, FLAG: u8, PREFIX: u16, COPY: u16, TEST: u16>(cx, r, ip, i, view) {
        let cx: *mut LaneContext = row_context::<OP>(cx);
        // A loop site's backward jump (`FLAG_LOOP`) warming up takes its jump here, with the fuel
        // spent here, as the site's body does. Fuel out, or a site past its warm-up, leaves to that
        // body (`loop_jump_miss`), which spends the fuel and decides the site itself.
        if const { FLAG == FLAG_LOOP } {
            let site = i.loop_site();
            if unsafe { (*cx).fuel } == 0 || !site.warm_backedge() {
                sibling!(crate::dispatch_fast::loop_jump_miss, r, ip, view)
            }
            unsafe { (*cx).fuel -= 1 };
            let header = unsafe { ip.byte_offset(site.jump) };
            next!(cx, r, header, Carried::script_in(cx, view))
        }
        // A comparison jump's operator is a constant of its record: its first run moves the record to
        // the instance whose `FLAG` names the operator (`compare_jump_row`), where the comparison is a
        // constant and its row folds to that operator's test rather than matching every comparison.
        if const { OP == quench_runtime::staged::COMPARE_JUMP_ROW && FLAG == FLAG_UNREAD
            && PREFIX == quench_runtime::staged::NO_LINK && COPY == quench_runtime::staged::NO_LINK && TEST == quench_runtime::staged::NO_LINK } {
            // The operator is the record's field A (`binary_operator_field`); the instance is taken only
            // where that operator names the comparison the record decodes to.
            let operator = u32::from(i.a);
            let decodes_so = matches!(Operation::<u64, ()>::decode_generic(quench_runtime::staged::Fields::wide(LaneFields::<OP>(i))),
                Some(Operation::CompareJump { comparison, .. }) if comparison == quench_runtime::staged::Comparison::of_operator(operator));
            // A register-constant form's constant is a static fact of the record: it moves into the
            // record's `mode` (zero on an unfused record), which the formed instance reads it from.
            let right = Operand(i.c);
            let constant = (right.kind() == Some(quench_runtime::bytecode::OperandKind::Constant))
                .then(|| unsafe { &*(*cx).constants }.get(usize::from(right.payload())).copied()).flatten();
            let formable = right.kind() != Some(quench_runtime::bytecode::OperandKind::Constant) || constant.is_some();
            // A register tested against a constant `null` or `undefined`: its tag decides it (`Comparison::Nullish`).
            if decodes_so && Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register)
                && let Some(handler) = constant.and_then(|constant| nullish_jump_row::<BACKWARD>(operator, constant)) {
                requicken(ip, handler);
                sibling!(handler, r, ip, view)
            }
            // A register tested against a constant Boolean (`x === true`, `x !== false`): identity decides it (`Comparison::Boolean`).
            if decodes_so && Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register)
                && let Some(handler) = constant.and_then(|constant| boolean_jump_row::<BACKWARD>(operator, constant)) {
                requicken(ip, handler);
                sibling!(handler, r, ip, view)
            }
            if decodes_so && formable && let Some(handler) = compare_jump_row::<BACKWARD>(operator, Operand(i.b), right) {
                if let (Some(constant), Some(true)) = (constant, compare_operands_of::<BACKWARD>(handler)) {
                    // SAFETY: `ip` is this record of the running view, whose handler changes with it here.
                    unsafe { (*ip.cast_mut()).mode = constant.to_bits() };
                }
                requicken(ip, handler);
                sibling!(handler, r, ip, view)
            }
        }
        // SAFETY: `compare_jump_row` chose a formed instance from the record's own operand kinds.
        if let Some(constant) = const { compare_operands(FLAG) } {
            unsafe {
                std::hint::assert_unchecked(Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register));
                std::hint::assert_unchecked(Operand(i.c).kind() == Some(if constant { quench_runtime::bytecode::OperandKind::Constant } else { quench_runtime::bytecode::OperandKind::Register }));
            }
        }
        let fields = LaneFields::<OP>(i);
        // A loop's exit decodes by its names row (`ForInNext`), any other jump by the flow decoder.
        let decoded = if let Some((strict, negated, null)) = const { nullish_flag(FLAG) } {
            match Operation::decode_generic(quench_runtime::staged::Fields::wide(fields)) {
                Some(Operation::CompareJump { left, right, negate, .. }) => {
                    let payload = quench_runtime::bytecode::Operand::PAYLOAD_MASK;
                    let expected = if null { quench_runtime::ValueType::Null } else { quench_runtime::ValueType::Undefined };
                    Some(Operation::CompareJump {
                        comparison: quench_runtime::staged::Comparison::Nullish { expected, strict, negated },
                        left: quench_runtime::bytecode::Operand(left.0 & payload), right, negate,
                    })
                }
                other => other,
            }
        } else if let Some((expected, negated)) = const { boolean_flag(FLAG) } {
            match Operation::decode_generic(quench_runtime::staged::Fields::wide(fields)) {
                Some(Operation::CompareJump { left, right, negate, .. }) => {
                    let payload = quench_runtime::bytecode::Operand::PAYLOAD_MASK;
                    Some(Operation::CompareJump {
                        comparison: quench_runtime::staged::Comparison::Boolean { expected, negated },
                        left: quench_runtime::bytecode::Operand(left.0 & payload), right, negate,
                    })
                }
                other => other,
            }
        } else if const { compare_flag(FLAG).is_some() } {
            match Operation::decode_generic(quench_runtime::staged::Fields::wide(fields)) {
                Some(Operation::CompareJump { left, right, negate, .. }) => {
                    // The instance's operand form: the tags it fixes, so the operand reads test none.
                    const CONSTANT_TAG: u16 = (quench_runtime::bytecode::OperandKind::Constant as u16) << 14;
                    let payload = quench_runtime::bytecode::Operand::PAYLOAD_MASK;
                    let (left, right) = match const { compare_operands(FLAG) } {
                        Some(false) => (quench_runtime::bytecode::Operand(left.0 & payload), quench_runtime::bytecode::Operand(right.0 & payload)),
                        Some(true) => (quench_runtime::bytecode::Operand(left.0 & payload), quench_runtime::bytecode::Operand((right.0 & payload) | CONSTANT_TAG)),
                        None => (left, right),
                    };
                    Some(Operation::CompareJump {
                        comparison: quench_runtime::staged::Comparison::of_operator(const { match compare_flag(FLAG) { Some(operator) => operator, None => 0 } }),
                        left, right, negate,
                    })
                }
                other => other,
            }
        } else if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Names)) } {
            Operation::decode_names(quench_runtime::staged::Fields::wide(fields))
        } else if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Generic)) } {
            Operation::decode_generic(quench_runtime::staged::Fields::wide(fields))
        } else if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::WasmJump)) } {
            Operation::decode_wasm_jump(quench_runtime::staged::Fields::wide(fields))
        } else {
            Operation::decode_flow(fields, quench_runtime::staged::DecodeContext::EMPTY)
        };
        let Some(operation) = decoded else {
            sibling!(general_step_in_lane, r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        // A loop's exit writes its result register, so no producer's accumulator carries past it.
        let carried = if const { LaneFields::<OP>::RESULT_A } { Carried::past_result(view) } else { view };
        let mut frame = row_frame::<OP, ACC_NONE, FLAG_UNREAD>(cx, r, ip, i, view);
        // A register-constant form reads its constant from the record (`mode`, set where the record took
        // this instance), not from the program's constants behind a bounds test.
        if const { matches!(compare_operands(FLAG), Some(true)) } {
            frame.reads = frame.reads.with_immediate(Value::from_bits(i.mode));
        }
        // A proven instance's operands are int32s the view's kinds prove (`proven_compare_jump`), which the staged
        // comparison reads untagged, as `operator_row`'s proven forms do.
        if const { proven_compare_flag(FLAG) } { frame.operands_int = true; }
        match row_step!(LaneFields::<OP>::OPCODE, &mut stage, &mut frame, operation) {
            Step::Control(LaneControl::Edge(Edge::Target)) => {
                if const { TEST != quench_runtime::staged::NO_LINK } {
                    target_run!(cx, r, ip, carried, PREFIX, COPY, TEST)
                } else {
                    resume!(cx, crate::dispatch_fast::take_jump(cx, r, ip, BACKWARD, carried, None))
                }
            }
            // A table's entry is the jump record `k` places after the table record (validation places
            // `entries` of them after it), and the lane jumps from that record.
            Step::Control(LaneControl::Edge(Edge::Entry(k))) => resume!(cx, crate::dispatch_fast::take_jump(cx, r, unsafe { ip.add(1 + k as usize) }, BACKWARD, carried, None)),
            Step::Control(LaneControl::Edge(Edge::Leave)) => unreachable!("a jump leaves no lane run"),
            Step::Control(LaneControl::Resumed(_) | LaneControl::Suspend(_) | LaneControl::Edge(Edge::Transfer)) => unreachable!("a jump transfers no control"),
            Step::Control(LaneControl::Edge(Edge::Following)) | Step::Value(_) => next!(cx, r, following(ip), carried),
            Step::Unresolved => sibling!(const { jump_row_miss::<BACKWARD>(LaneFields::<OP>::OPCODE) }, r, ip, view),
        }
    }
}

view_handler! {
    /// Where a generated row's planned named read misses (`generated_row`'s `property_miss!`): the own
    /// read past its record's hint, which reads through the site's cache and rebinds the hint; a held
    /// read, the site's holder entry. Out of the row's body, so each row instance holds one jump here
    /// rather than this chain at each of its misses.
    #[inline(never)]
    pub(crate) fn property_miss_row<OP: u16, ACC: u8, FLAG: u8>(cx, r, ip, i, view) {
        let cx: *mut LaneContext = row_context::<OP>(cx);
        let script: *mut LaneContext = view.memory.bytes.cast();
        // A local's read past its record's hint: the cached read of its site's tier (`local_field_miss`).
        if const { FLAG == crate::dispatch_fast::LOCAL_FIELD_SITE } {
            sibling!(crate::dispatch_fast::local_field_miss, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::general_site(FLAG) } {
            // The general read the host path did not answer: its activation path, as `lane_get_field` made it.
            sibling!(crate::dispatch_fast::row_get_field_general, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::sink_site(FLAG) } {
            // The general read and store, which repeats the side-effect-free reads.
            sibling!(crate::dispatch_fast::row_get_field_sink, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::entry_site(FLAG) } {
            // The polymorphic read past its inline entries probes the hash (`row_polymorphic_miss`); the
            // hashed read, the holder's and the inherited walk's take the general read, which moves the record on.
            if const { FLAG == crate::dispatch_fast::POLYMORPHIC_SITE } {
                sibling!(crate::dispatch_fast::row_polymorphic_miss, r, ip, Carried::script_in(script, view))
            }
            if const { FLAG == crate::dispatch_fast::HASHED_SITE } {
                sibling!(crate::dispatch_fast::row_get_field_general, r, ip, Carried::script_in(script, view))
            }
            sibling!(crate::dispatch_fast::row_get_field_miss, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::returning_field_site(FLAG) } {
            // A returning read's stale hint: the returning miss answers and moves the record on.
            by_leaf!(crate::dispatch_fast::returning_leaf(FLAG), |L| sibling!(crate::dispatch_fast::row_returning_field_miss::<L>, r, ip, Carried::script_in(script, view)))
        }
        if const { crate::dispatch_fast::private_field_site(FLAG) } {
            // A method, accessor or missing private field: the general private read.
            sibling!(get_private_field_miss, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::cached_field_site(FLAG) } {
            // A read the cache does not answer: the general read, which runs the getter.
            sibling!(crate::dispatch_fast::row_get_field_general, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::held_site(FLAG) && !crate::dispatch_fast::held_other_site(FLAG) } {
            // A direct object's miss; the read of any other receiver's object part.
            if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) {
                sibling!(generated_row!(OP, ACC, crate::dispatch_fast::HELD_OTHER_THIS), r, ip, Carried::script_in(script, view))
            }
            sibling!(generated_row!(OP, ACC, crate::dispatch_fast::HELD_OTHER_REGISTER), r, ip, Carried::script_in(script, view))
        }
        if const { FLAG == crate::dispatch_fast::STRING_SITE } {
            sibling!(row_get_field_string_refresh, r, ip, Carried::script_in(script, view))
        }
        if const { FLAG == crate::dispatch_fast::NUMBER_SITE } {
            sibling!(crate::dispatch_fast::row_get_field_number_refresh, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::nested_site(FLAG) } {
            // A nested read whose hops the record does not hold (or whose steps miss): the hand
            // read that refreshes the hint from the steps' entries.
            sibling!(get_field_nested_miss, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::own_constant_site(FLAG) } {
            // Another object, or the object was written: the site reads as its tier decides
            // and never holds an own constant again.
            sibling!(crate::dispatch_fast::refuse_own_constant_row, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::length_site(FLAG) } {
            // Another receiver, or a form the row does not read: the general length reads.
            sibling!(crate::dispatch_fast::row_length_other, r, ip, Carried::script_in(script, view))
        }
        if const { FLAG == crate::dispatch_fast::TYPED_LENGTH_SITE } {
            // A receiver the host read does not answer: an array's or a string's length is the array row's.
            sibling!(generated_row!(OP, ACC, crate::dispatch_fast::ARRAY_LENGTH_SITE), r, ip, Carried::script_in(script, view))
        }
        if const { FLAG == crate::dispatch_fast::GEOMETRY_SITE } {
            // A name the view's geometry does not answer (a shadowed or ordinary one): the general read.
            sibling!(crate::dispatch_fast::row_get_field_general, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::cell_own_site(FLAG) } {
            // The record moves on as the site's tier decides, which rebinds the hint.
            sibling!(row_get_field_miss, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::getter_site(FLAG) } {
            // The getter's refresh makes the hint, or reads through the getter's activation.
            sibling!(crate::dispatch_fast::getters::row_get_field_getter_refresh, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::inherited_site(FLAG) && !crate::dispatch_fast::inherited_other_site(FLAG) } {
            // A direct object's miss; the read of any other receiver's object part.
            if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) {
                sibling!(generated_row!(OP, ACC, crate::dispatch_fast::INHERITED_OTHER_THIS), r, ip, Carried::script_in(script, view))
            }
            sibling!(generated_row!(OP, ACC, crate::dispatch_fast::INHERITED_OTHER_REGISTER), r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::inherited_other_site(FLAG) } {
            // The inherited chain walk (`INHERITED_WALK_SITE`) answers what the record's hint did not.
            sibling!(generated_row!(OP, ACC, crate::dispatch_fast::INHERITED_WALK_SITE), r, ip, Carried::script_in(script, view))
        }
        if const { FLAG == crate::dispatch_fast::HELD_CELL_REGISTER } {
            sibling!(row_get_field_holder_cell_refresh, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::held_other_site(FLAG) } {
            if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) {
                sibling!(row_get_field_holder_refresh::<true>, r, ip, Carried::script_in(script, view))
            }
            sibling!(row_get_field_holder_refresh::<false>, r, ip, Carried::script_in(script, view))
        }
        if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) {
            sibling!(row_get_field_own_refresh::<true, true>, r, ip, Carried::script_in(script, view))
        }
        sibling!(row_get_field_own_refresh::<false, true>, r, ip, Carried::script_in(script, view))
    }
}

/// Whether a view can select accumulator field `acc` for opcode `op`'s record
/// (`accumulator_field`): a register field it reads, or the first register of its register pair.
pub(super) const fn accumulator_readable(op: Op, acc: u8) -> bool {
    let fields = quench_runtime::bytecode::InstructionField::ALL;
    let mut at = 0;
    while at < fields.len() {
        if fields[at].accumulator() == acc && op.field_layout(fields[at]).reads_register() {
            return true;
        }
        at += 1;
    }
    acc == ACC_PAIR && matches!(op.immediate_layout(), ImmediateLayout::RegisterPair)
}

/// The multipliers of `generated_row_shard`'s hash of the opcode and the site fact.
pub(super) const OP_HASH_MULTIPLIER: usize = 7;
pub(super) const FLAG_HASH_MULTIPLIER: usize = 3;
/// The first numeric shard module, and how many numeric shards there are after it.
pub(super) const NUMERIC_SHARD_BASE: usize = 16;
pub(super) const NUMERIC_SHARDS: usize = 4;
/// The shard modules of every other row.
pub(super) const GENERIC_SHARDS: usize = 16;

/// The shard module of `generated_row!(OP, ACC, FLAG)`'s body (`generated_rows_*`): 16 to 19 for a numeric row
/// (`numeric_row`), so an edit to the Number step recompiles only those units (its 75 rows were in all 16 beside
/// 1,224 others); every other row keeps its module, so its unit's inlining stays as it was.
pub(super) const fn generated_row_shard(op: u16, acc: u8, flag: u8) -> usize {
    let hash = op as usize * OP_HASH_MULTIPLIER + flag as usize * FLAG_HASH_MULTIPLIER + acc as usize;
    if crate::dispatch_fast::numeric_row(&[op]) { NUMERIC_SHARD_BASE + hash % NUMERIC_SHARDS } else { hash % GENERIC_SHARDS }
}

/// The lane handler of opcode `OP`'s staged row at accumulator field `ACC` and site fact `FLAG`
/// (`generated_row!`, `generated_row.rs`). Its instances are many and large, and rustc keeps all
/// instances of one function in its module's codegen unit, so the body lives in 20 shard modules.
/// Only constant evaluation may call this (`generated_row!`): a compiled call would name every shard's instance.
pub(crate) const fn generated_row_handler<const OP: u16, const ACC: u8, const FLAG: u8>() -> Handler {
    match generated_row_shard(OP, ACC, FLAG) {
        0 => generated_rows_0::generated_row::<OP, ACC, FLAG>,
        1 => generated_rows_1::generated_row::<OP, ACC, FLAG>,
        2 => generated_rows_2::generated_row::<OP, ACC, FLAG>,
        3 => generated_rows_3::generated_row::<OP, ACC, FLAG>,
        4 => generated_rows_4::generated_row::<OP, ACC, FLAG>,
        5 => generated_rows_5::generated_row::<OP, ACC, FLAG>,
        6 => generated_rows_6::generated_row::<OP, ACC, FLAG>,
        7 => generated_rows_7::generated_row::<OP, ACC, FLAG>,
        8 => generated_rows_8::generated_row::<OP, ACC, FLAG>,
        9 => generated_rows_9::generated_row::<OP, ACC, FLAG>,
        10 => generated_rows_10::generated_row::<OP, ACC, FLAG>,
        11 => generated_rows_11::generated_row::<OP, ACC, FLAG>,
        12 => generated_rows_12::generated_row::<OP, ACC, FLAG>,
        13 => generated_rows_13::generated_row::<OP, ACC, FLAG>,
        14 => generated_rows_14::generated_row::<OP, ACC, FLAG>,
        15 => generated_rows_15::generated_row::<OP, ACC, FLAG>,
        16 => generated_rows_16::generated_row::<OP, ACC, FLAG>,
        17 => generated_rows_17::generated_row::<OP, ACC, FLAG>,
        18 => generated_rows_18::generated_row::<OP, ACC, FLAG>,
        _ => generated_rows_19::generated_row::<OP, ACC, FLAG>,
    }
}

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
    /// Private names and defined fields (`private_miss_of`).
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
    /// Vector regions (`vector_miss_of`).
    pub(crate) const VECTOR: u16 = 12 << 8;
    /// Generator resumes and suspensions (`generator_miss_of`).
    pub(crate) const GENERATOR: u16 = 13 << 8;
    /// The family of `miss`.
    pub(crate) const fn of(miss: u16) -> u16 { miss & FAMILY_MASK }
    /// The family's static parameters in `miss`.
    pub(crate) const fn parameters(miss: u16) -> u8 { (miss & PARAMETER_MASK) as u8 }
}

/// The body that completes protocol record `miss` (`protocol_row`) when its row leaves the record
/// unresolved: the one place a former hand handler's body remains, named `x_miss`. Each family's
/// table maps its parameters to the instantiation the record had.
pub(crate) const fn protocol_miss(miss: u16) -> Handler {
    use protocol_family as F;
    match F::of(miss) {
        F::ELEMENT => super::super::element_miss_of(F::parameters(miss)),
        F::PRIVATE => super::super::private_miss_of(F::parameters(miss)),
        F::SCRIPT_CALL => super::super::script_call_miss_of(F::parameters(miss)),
        F::ITERATION => super::super::iteration_miss_of(F::parameters(miss)),
        F::NATIVE_CALL => super::super::native_call_miss_of(F::parameters(miss)),
        F::LOOP => super::super::loop_miss_of(F::parameters(miss)),
        F::CONSTRUCT => super::super::construct_miss_of(F::parameters(miss)),
        F::ENTRY => super::super::entry_miss_of(F::parameters(miss)),
        _ => later_protocol_miss(miss),
    }
}

/// The families of `protocol_miss` past its first eight arms, which it hands on unchanged.
pub(super) const fn later_protocol_miss(miss: u16) -> Handler {
    use protocol_family as F;
    match F::of(miss) {
        F::RETURN => super::super::return_miss_of(F::parameters(miss)),
        F::FRAME_CALL => super::super::frame_call_miss_of(F::parameters(miss)),
        F::LEAF_CALL => super::super::leaf_call_miss_of(F::parameters(miss)),
        F::VECTOR => super::super::vector_miss_of(F::parameters(miss)),
        F::GENERATOR => super::super::generator_miss_of(F::parameters(miss)),
        _ => general_step_in_lane,
    }
}

/// Whether opcode `op`'s protocol row (`protocol_row`) completes no record: its decoder is none of the
/// ones `row_decode!` decodes (a call's, a named read's, or no staged decoder at all), so the row
/// decodes to nothing and leaves at its miss on every record. Keep this list in step with `row_decode!`.
pub(crate) const fn protocol_row_declines(op: Op) -> bool {
    !matches!(op.staged(), Some(
        quench_runtime::bytecode::Decoder::Flow | quench_runtime::bytecode::Decoder::Local | quench_runtime::bytecode::Decoder::Value
            | quench_runtime::bytecode::Decoder::Generic | quench_runtime::bytecode::Decoder::WasmInt | quench_runtime::bytecode::Decoder::Names
            | quench_runtime::bytecode::Decoder::Element | quench_runtime::bytecode::Decoder::WasmFloat | quench_runtime::bytecode::Decoder::WasmState
            | quench_runtime::bytecode::Decoder::WasmMemory | quench_runtime::bytecode::Decoder::WasmVector | quench_runtime::bytecode::Decoder::Literal
            | quench_runtime::bytecode::Decoder::Lane | quench_runtime::bytecode::Decoder::Proved))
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
