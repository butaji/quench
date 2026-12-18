// Ordinary staged rows: all opcodes outside property read, field store, element access, and unread flag roles.
// Expanded once per ordinary shard module (`generated_rows_*`) and as a fallback helper in specialized shards.

macro_rules! ordinary_row_body {
    ($op:ident, $acc:ident, $flag:ident, $trusts_this:expr, $cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) => {{
        let $cx: *mut LaneContext = row_context::<$op>($cx);
        if const {
            LaneFields::<$op, $flag>::OPCODE
                .result_layout()
                .allowed_flags()
                != 0
                && !local_result_site($op, $flag)
        } {
            unsafe {
                std::hint::assert_unchecked(
                    $i.a <= quench_runtime::bytecode::REGISTER_MASK,
                )
            }
        }
        let fields = LaneFields::<$op, $flag>($i);
        let decoded = if const {
            quench_runtime::staged::super_const_array_family(LaneFields::<$op, $flag>::OPCODE)
        } {
            Operation::decode_literal_with(
                quench_runtime::staged::Fields::wide(fields),
                unsafe {
                    crate::dispatch_fast::super_parts_in_lane($cx, $i.imm() as usize)
                },
                || (),
            )
        } else {
            fields.decode()
        };
        let Some(mut operation) = decoded else {
            sibling!(general_step_in_lane, $r, $ip, $view)
        };
        if const { $flag == FLAG_ROOT } {
            operation = operation.rooted();
        }
        let local = if const { local_result_site($op, $flag) } {
            let register = quench_runtime::bytecode::Register::from_raw(
                $i.a & quench_runtime::bytecode::REGISTER_MASK,
            );
            let Some(slot) = (unsafe {
                crate::dispatch_fast::numeric_local_slot($cx, register.raw())
            }) else {
                sibling!(general_step_in_lane, $r, $ip, $view)
            };
            Some((register, slot, $r.get(register)))
        } else {
            None
        };
        let collects_feedback = const { is_notes_row::<$op, $flag>() }
            && unsafe { crate::dispatch_fast::operand_feedback::collects_feedback($cx) };
        let operands = if collects_feedback && const { $flag == FLAG_REGISTERS } {
            (
                $r.get(Register::from_raw(
                    $i.b & quench_runtime::bytecode::Operand::PAYLOAD_MASK,
                )),
                $r.get(Register::from_raw(
                    $i.c & quench_runtime::bytecode::Operand::PAYLOAD_MASK,
                )),
            )
        } else if collects_feedback {
            crate::dispatch_fast::operand_feedback::row_operands($cx, $r, $i)
        } else {
            (Value::integer(0), Value::integer(0))
        };
        let arithmetic = if const { is_notes_row::<$op, $flag>() } {
            operation.is_float_arithmetic()
        } else {
            false
        };
        let step = (const { select_ordinary_step::<$op, $acc, $flag>() })(
            $cx,
            $r,
            $ip,
            $i,
            $view,
            operation,
            arithmetic,
            $trusts_this,
        );
        if collects_feedback {
            if !arithmetic && let Step::Value(value) = step {
                // SAFETY: the record is this arithmetic record of the running view.
                unsafe {
                    crate::dispatch_fast::operand_feedback::note_unless_int32(
                        $cx,
                        $ip,
                        operands,
                        Value::from_bits(value),
                    )
                };
            }
        }
        match step {
            Step::Value(value) => {
                if const { local_result_site($op, $flag) } {
                    let Some((register, slot, kept)) = local else {
                        unreachable!()
                    };
                    // SAFETY: `numeric_local_slot` gave a live local slot of the running frame.
                    unsafe { *slot = Value::from_bits(value) };
                    $r.set(register, kept);
                    next!($cx, $r, following($ip), $view)
                } else {
                    if const {
                        !quench_runtime::staged::row_writes_result(
                            LaneFields::<$op, $flag>::OPCODE,
                        )
                    } {
                        $r.set(Register::from_raw($i.a), Value::from_bits(value));
                    }
                    if const { row_produces(LaneFields::<$op, $flag>::OPCODE) } {
                        next!(
                            $cx,
                            $r,
                            following($ip),
                            Carried {
                                acc: Slot::of(Value::from_bits(value)),
                                ..$view
                            }
                        )
                    }
                    next!($cx, $r, following($ip), $view)
                }
            }
            Step::Control(LaneControl::Edge(Edge::Leave)) => {
                return exit($cx, LaneExit::At(($ip) as usize))
            }
            Step::Control(LaneControl::Resumed(resumed)) => resume!($cx, resumed),
            Step::Control(_) | Step::Unresolved => {
                if const { local_result_site($op, $flag) } {
                    if let Some((register, _, kept)) = local {
                        $r.set(register, kept);
                    }
                }
                sibling!(
                    const { row_miss::<$flag>(LaneFields::<$op, $flag>::OPCODE) }.dispatch(),
                    $r,
                    $ip,
                    $view
                )
            }
        }
    }};
}

macro_rules! define_ordinary_row {
    (pub $name:ident, $trusts_this:expr) => {
        view_handler! {
            pub(crate) fn $name<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(cx, r, ip, i, view) {
                ordinary_row_body!(OP, ACC, FLAG, $trusts_this, cx, r, ip, i, view)
            }
        }
    };
    (inline $name:ident, $trusts_this:expr) => {
        view_handler! {
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn $name<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(cx, r, ip, i, view) {
                ordinary_row_body!(OP, ACC, FLAG, $trusts_this, cx, r, ip, i, view)
            }
        }
    };
}
