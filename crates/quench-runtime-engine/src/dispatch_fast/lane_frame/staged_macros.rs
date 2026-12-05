//! The staged row macros: `row_step`, the target run macros and `row_decode`.

use super::*;

/// `staged::step` of opcode `$op`'s row, compiled as only the part the row reaches
/// (`staged::row_step`): each family is an `if const` branch, which rustc compiles only when taken.  // AUDIT(TOD-2539 #22) open work order (do it, then delete this comment; never delete it unfixed): Merge row_step and row_decode into one staged-row macro that reads Decoder once; delete the duplicate Decoder matches.
macro_rules! row_step {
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
/// One prefix row of a backward jump's target run (`FUSED_TARGET`), run at `$at`: a value row, its register
/// write and its accumulator carried on as a chain's link does. `$at` advances to the record after it. A miss
/// takes the row's own miss at its record. `$cx`, `$r`, `$at` and `$carried` are the caller's names; `$prefix`
/// is the row's const param.
macro_rules! target_prefix_row {
    ($cx:ident, $r:ident, $at:ident, $carried:ident, $prefix:ident) => {{
        // SAFETY: `$at` is a validated record of the view.
        let prefix_i = unsafe { &*$at };
        // The prefix at flag `$flag`.
        macro_rules! prefix_at {
            ($flag:expr) => {{
                let fields = LaneFields::<$prefix, { $flag }>(prefix_i);
                let Some(operation) = row_decode!($prefix, { $flag }, fields) else {
                    sibling!(general_step_in_lane, $r, $at, $carried)
                };
                let mut stage = Concrete::new(std::ptr::null());
                let mut frame =
                    row_frame::<$prefix, ACC_NONE, { $flag }>($cx, $r, $at, prefix_i, $carried);
                match row_step!(
                    LaneFields::<$prefix>::OPCODE,
                    &mut stage,
                    &mut frame,
                    operation
                ) {
                    Step::Value(value) => {
                        if const {
                            !quench_runtime::staged::row_writes_result(
                                LaneFields::<$prefix>::OPCODE,
                            )
                        } {
                            $r.set(prefix_i.a, Value::from_bits(value));
                        }
                        if const { row_produces(LaneFields::<$prefix>::OPCODE) } {
                            $carried = Carried {
                                acc: Slot::of(Value::from_bits(value)),
                                ..$carried
                            };
                        }
                        $at = following($at);
                    }
                    Step::Control(_) | Step::Unresolved => sibling!(
                        const { row_miss::<{ $flag }>(LaneFields::<$prefix>::OPCODE) },
                        $r,
                        $at,
                        $carried
                    ),
                }
            }};
        }
        if const { LaneFields::<$prefix>::FLAG_ROLE } {
            if prefix_i.imm() != 0 {
                prefix_at!(FLAG_SET)
            } else {
                prefix_at!(FLAG_CLEAR)
            }
        } else {
            prefix_at!(FLAG_UNREAD)
        }
    }};
}
/// The conditional test `$test` of a target run at its record `$at` (`$test_i`) with the run's `$carried`, as `compare_jump_row`'s
/// instance runs it: `$comparison` (`Some`) folds its row to that comparison; `$constant` states the operand kinds; `$held` as `target_run`'s.
macro_rules! target_test {
    ($cx:ident, $r:ident, $at:ident, $test_i:ident, $carried:ident, $test:ident, $comparison:expr, $constant:expr, $held:expr) => {{
        // SAFETY: the arm below tested the operand kinds `$constant` states (`compare_operands`).
        if let Some(constant) = $constant {
            unsafe {
                std::hint::assert_unchecked(
                    Operand($test_i.b).kind()
                        == Some(quench_runtime::bytecode::OperandKind::Register),
                );
                std::hint::assert_unchecked(
                    Operand($test_i.c).kind()
                        == Some(if constant {
                            quench_runtime::bytecode::OperandKind::Constant
                        } else {
                            quench_runtime::bytecode::OperandKind::Register
                        }),
                );
            }
        }
        let fields = LaneFields::<$test, { FLAG_UNREAD }>($test_i);
        let held: Option<u64> = $held;
        let decoded = match ($comparison, row_decode!($test, { FLAG_UNREAD }, fields)) {
            (
                Some(comparison),
                // HAND-WRITTEN [Operation CompareJump]
                // Why: rewrites a CompareJump row's left operand to a constant zero when a value is held, instead of the decode deciding it.
                // Delete by: the held operand becomes an edge fact minted at publish, so the CompareJump row decodes with it and needs no rewrite.
                Some(Operation::CompareJump {
                    left,
                    right,
                    negate,
                    ..
                }),
            ) => {
                let left = if held.is_some() {
                    Operand::constant(0).unwrap_or(left)
                } else {
                    left
                };
                // HAND-WRITTEN [Operation CompareJump]
                // Why: rebuilds the CompareJump row with the folded left operand, instead of letting the row decode carry it.
                // Delete by: decode the row once from the instruction with Operation decode and carry the held constant as a staged fact.
                Some(Operation::CompareJump {
                    comparison,
                    left,
                    right,
                    negate,
                })
            }
            (_, decoded) => decoded,
        };
        let Some(operation) = decoded else {
            sibling!(general_step_in_lane, $r, $at, $carried)
        };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = row_frame::<$test, ACC_NONE, FLAG_UNREAD>($cx, $r, $at, $test_i, $carried);
        if let Some(word) = held {
            frame.reads = frame
                .reads
                .with_immediate(Value::integer(word as u32 as i32));
        }
        match row_step!(
            LaneFields::<$test>::OPCODE,
            &mut stage,
            &mut frame,
            operation
        ) {
            Step::Control(LaneControl::Edge(Edge::Target)) => {
                // SAFETY: as the read of `$test_i` above.
                let backward_test = unsafe { (*$at).jump() } <= 0;
                resume!(
                    $cx,
                    crate::dispatch_fast::take_jump($cx, $r, $at, backward_test, $carried, None)
                )
            }
            Step::Control(LaneControl::Edge(Edge::Following)) | Step::Value(_) => {
                next!($cx, $r, following($at), $carried)
            }
            Step::Control(_) | Step::Unresolved => sibling!(
                const { row_miss::<FLAG_UNREAD>(LaneFields::<$test>::OPCODE) },
                $r,
                $at,
                $carried
            ),
        }
    }};
}
/// A backward jump's target run (`FUSED_TARGET`), run in the jump's record `$ip` once the jump is taken: the
/// back edge's fuel check (a safepoint at the target, before its run, as `take_jump` makes it), then the
/// target's prefix row `$prefix` when it is not `NO_LINK` (`target_prefix_row`), then the copy row `$copy`
/// when it is not `NO_LINK` (a `Move` between the prefix and the test: its register write is the copy's own),
/// then the conditional test `$test` over its own fields, which continues at the test's taken or fall-through
/// edge. A miss takes the missing row's own miss at its record, as a fused record's miss does. Every path returns.
/// `$cx`, `$r`, `$ip` and `$carried` are the handler's own names; `$prefix`, `$copy` and `$test` are its const params.
macro_rules! target_run {
    (@held none) => { None };
    (@held $held:ident) => { Some($held) };
    // A comparison with no shared test (a nullish or Boolean test, a loose equality): the record's own row, which its first
    // run moved to the instance fixing its comparison (`row_jump`'s `FLAG_UNREAD` arm), rather than the generic switch.
    (@rare inline, $cx:ident, $r:ident, $at:ident, $c:ident) => { next!($cx, $r, $at, $c) };
    (@rare dispatch, $cx:ident, $r:ident, $at:ident, $c:ident) => { { std::hint::cold_path(); next!($cx, $r, $at, $c) } };
    ($cx:ident, $r:ident, $ip:ident, $carried:ident, $prefix:ident, $copy:ident, $test:ident) => { target_run!($cx, $r, $ip, $carried, $prefix, $copy, $test, 0, none, inline) };
    // `$cmp`, where not 0, is the test's comparison and operand form fixed at install
    // (`target_comparison`): the arm runs that test alone, with no switch on the record's operator.
    ($cx:ident, $r:ident, $ip:ident, $carried:ident, $prefix:ident, $copy:ident, $test:ident, $cmp:expr) => { target_run!($cx, $r, $ip, $carried, $prefix, $copy, $test, $cmp, none) };
    // `$held`, where given, is the int32 the test's left register holds, which the run just wrote
    // (`PROVEN_STEP`): with no load or tag test, a register-register test reads it as its record's
    // immediate, the left operand taken for a constant; a register-constant one compares it with the
    // int32 constant the word carries from `EQUALITY_IMMEDIATE_SHIFT` (the back edge's `mode` bits,
    // `proven_step_word`). Given only with a fixed comparison.
    ($cx:ident, $r:ident, $ip:ident, $carried:ident, $prefix:ident, $copy:ident, $test:ident, $cmp:expr, $held:tt) => { target_run!($cx, $r, $ip, $carried, $prefix, $copy, $test, $cmp, $held, dispatch) };
    ($cx:ident, $r:ident, $ip:ident, $carried:ident, $prefix:ident, $copy:ident, $test:ident, $cmp:expr, $held:tt, $rare:ident) => {{
        // SAFETY: the view records the distance to a validated jump target.
        let target: crate::dispatch_fast::Ip = unsafe { $ip.byte_offset((*$ip).jump()) };
        if script_fuel_out($cx) {
            return crate::dispatch_fast::safepoint_at($ip, target, $carried.acc);
        }
        let mut at: crate::dispatch_fast::Ip = target;
        let mut carried: Carried = $carried;
        if const { $prefix != quench_runtime::staged::NO_LINK } {
            target_prefix_row!($cx, $r, at, carried, $prefix);
        }
        if const { $copy != quench_runtime::staged::NO_LINK } {
            target_prefix_row!($cx, $r, at, carried, $copy);
        }
        // SAFETY: `at` is the target or the record the prefix rows fall through to, a validated record of the view.
        let test_i = unsafe { &*at };
        // The test at comparison `$comparison` (`Some`, a constant of the arm), or `None`, the record's own comparison (`target_test`).
        macro_rules! test_run { ($comparison:expr, $constant:expr) => { target_test!($cx, $r, at, test_i, carried, $test, $comparison, $constant, target_run!(@held $held)) }; }
        if const { $test == quench_runtime::staged::COMPARE_JUMP_ROW && $cmp != 0 && target_comparison_of($cmp).1 } {
            let held: Option<u64> = target_run!(@held $held);
            if let Some(word) = held {
                // The test jumps where its comparison fails (`Operation::decode_compare`).
                if int32_comparison_holds(const { target_comparison_of($cmp).0 }, word as u32 as i32, (word >> EQUALITY_IMMEDIATE_SHIFT) as u32 as i32) {
                    next!($cx, $r, following(at), carried)
                }
                // SAFETY: `at` is the test's record, a validated record of the view.
                let backward_test = unsafe { (*at).jump() } <= 0;
                resume!($cx, crate::dispatch_fast::take_jump($cx, $r, at, backward_test, carried, None))
            }
        }
        if const { $test == quench_runtime::staged::COMPARE_JUMP_ROW && $cmp != 0 } {
            let (operator, constant) = const { target_comparison_of($cmp) };
            test_run!(Some(Comparison::of_operator(operator)), Some(constant))
        }
        if const { $test == quench_runtime::staged::COMPARE_JUMP_ROW } {
            // A loop's test is almost always a relation or a strict equality over a register and a register or a constant: its
            // code, fixed at install in the record's `mode` (`TARGET_TEST_SHIFT`), names its shared instance; any other is rare.
            // SAFETY: `$ip` is the handler's own record.
            let code = (unsafe { (*$ip).mode } >> TARGET_TEST_SHIFT) as usize & 15;
            if code != 0 { sibling!(TARGET_TESTS[code - 1], $r, at, carried) }
            target_run!(@rare $rare, $cx, $r, at, carried);
        }
        test_run!(None::<Comparison>, None::<bool>)
    }};
}
/// Opcode `$op`'s staged operation decoded from `$fields` by its row family's one decoder. Each
/// decoder is an `if const` branch: rustc compiles only the taken one (it compiles every arm of a
/// `match` on a constant).  // AUDIT(TOD-2539 #22) open work order (do it, then delete this comment; never delete it unfixed): Fold this into row_step as one macro keyed on the staged Decoder; delete the separate decode arm list.
macro_rules! row_decode {
    ($op:ident, $flag:expr, $fields:ident) => {
        if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::Flow)
            )
        } {
            Operation::decode_flow($fields, quench_runtime::staged::DecodeContext::EMPTY)
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::Local)
            )
        } {
            Operation::decode_local(quench_runtime::staged::Fields::wide($fields))
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::Value)
            )
        } {
            Operation::decode_value(quench_runtime::staged::Fields::wide($fields))
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::Generic)
            )
        } {
            Operation::decode_generic(quench_runtime::staged::Fields::wide($fields))
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::WasmInt)
            )
        } {
            Operation::decode_wasm_int(quench_runtime::staged::Fields::wide($fields))
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::Names)
            )
        } {
            Operation::decode_names(quench_runtime::staged::Fields::wide($fields))
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::Element)
            )
        } {
            Operation::decode_element(quench_runtime::staged::Fields::wide($fields))
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::WasmFloat)
            )
        } {
            Operation::decode_wasm_float(quench_runtime::staged::Fields::wide($fields))
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::WasmState)
            )
        } {
            Operation::decode_wasm_state($fields, quench_runtime::staged::DecodeContext::EMPTY)
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::WasmMemory)
            )
        } {
            Operation::decode_wasm_access($fields, quench_runtime::staged::DecodeContext::EMPTY)
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::WasmVector)
            )
        } {
            Operation::decode_wasm_vector($fields, quench_runtime::staged::DecodeContext::EMPTY)
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::Property)
            )
        } {
            // A named read, a named store or `delete` (`f5df21c6c1`): without it every GetField row
            // decoded to nothing and left for the general step.
            Operation::decode_property(quench_runtime::staged::Fields::wide($fields))
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::Literal)
            )
        } {
            Operation::decode_literal(quench_runtime::staged::Fields::wide($fields), ())
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::Lane)
            )
        } {
            Operation::decode_lane(quench_runtime::staged::Fields::wide($fields))
        } else if const {
            matches!(
                LaneFields::<$op, $flag>::OPCODE.staged(),
                Some(quench_runtime::bytecode::Decoder::Proved)
            )
        } {
            // A by-name load's proof of its global is the lane's own binding (`row_frame`), so the
            // proof is the unit.
            Operation::decode_load_name(quench_runtime::staged::Fields::wide($fields), ())
        } else {
            None
        }
    };
}
