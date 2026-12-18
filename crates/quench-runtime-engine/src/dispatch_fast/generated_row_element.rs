// Element access rows (`GetIndex`, `SetIndex`): dense span writes and typed/dense keyed accesses.

macro_rules! define_element_rows {
    ($span_name:ident, $access_name:ident, $trusts_this:expr) => {
        view_handler! {
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn $span_name<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(cx, r, ip, i, view) {
                let cx: *mut LaneContext = row_context::<OP>(cx);
                if let Err(miss) = span_store::<OP>(cx, r, ip, i, view, None, false, || TYPED) {
                    sibling!(miss, r, ip, Carried::script_in(cx, view))
                }
                next!(cx, r, following(ip), view)
            }
        }

        view_handler! {
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn $access_name<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(cx, r, ip, i, view) {
                use crate::dispatch_fast::operand_feedback::OperandKinds;

                let cx: *mut LaneContext = row_context::<OP>(cx);
                unsafe {
                    std::hint::assert_unchecked(i.a <= quench_runtime::bytecode::REGISTER_MASK);
                    std::hint::assert_unchecked(i.b <= quench_runtime::bytecode::REGISTER_MASK);
                    std::hint::assert_unchecked(i.c <= quench_runtime::bytecode::REGISTER_MASK);
                }
                if const {
                    LaneFields::<OP, FLAG>::OPCODE
                        .result_layout()
                        .allowed_flags()
                        != 0
                        && !local_result_site(OP, FLAG)
                } {
                    unsafe {
                        std::hint::assert_unchecked(
                            i.a <= quench_runtime::bytecode::REGISTER_MASK,
                        )
                    }
                }
                let Some(mut operation) = LaneFields::<OP, FLAG>(i).decode() else {
                    sibling!(general_step_in_lane, r, ip, view)
                };
                if const { FLAG == FLAG_ROOT } {
                    operation = operation.rooted();
                }
                let mut stage = read_stage(cx);
                let mut frame = row_frame::<OP, ACC, FLAG>(cx, r, ip, i, view);
                frame.trust_this = $trusts_this;
                if const { crate::dispatch_fast::typed_site_kind(FLAG).is_some() } {
                    let index = const {
                        match crate::dispatch_fast::typed_site_kind(FLAG) {
                            Some(index) => index,
                            None => 0,
                        }
                    };
                    let script: *mut LaneContext = view.memory.bytes.cast();
                    frame.typed = Some((
                        quench_runtime::staged::typed_elements::native_kind_at(index),
                        unsafe { vm(script) }.heap_reads().typed_view_directory(),
                    ));
                }
                let step = step_row::<OP, _>(&mut stage, &mut frame, operation);
                if let Step::Value(value) = step
                    && unsafe { crate::dispatch_fast::operand_feedback::collects_feedback(cx) }
                {
                    let element = if const { crate::dispatch_fast::typed_site_kind(FLAG).is_some() }
                    {
                        OperandKinds::TYPED
                    } else {
                        OperandKinds::DENSE
                    };
                    let moved = if const {
                        crate::dispatch_fast::typed_site_kind(FLAG).is_some()
                            && !quench_runtime::staged::element_read_family(LaneFields::<OP, FLAG>::OPCODE)
                    } {
                        r.get(Register::from_raw(i.a))
                    } else {
                        Value::from_bits(value)
                    };
                    // SAFETY: the record is this element record of the running view.
                    unsafe { crate::dispatch_fast::operand_feedback::note_element(cx, ip, element, moved) };
                }
                match step {
                    Step::Value(value) => {
                        if const {
                            !quench_runtime::staged::row_writes_result(
                                LaneFields::<OP, FLAG>::OPCODE,
                            )
                        } {
                            r.set(Register::from_raw(i.a), Value::from_bits(value));
                        }
                        if const { row_produces(LaneFields::<OP, FLAG>::OPCODE) } {
                            next!(
                                cx,
                                r,
                                following(ip),
                                Carried {
                                    acc: Slot::of(Value::from_bits(value)),
                                    ..view
                                }
                            )
                        }
                        next!(cx, r, following(ip), view)
                    }
                    Step::Unresolved => {
                        let carried = Carried::script_in(cx, view);
                        let target = match const { select_element_unresolved_miss::<OP, FLAG, TYPED>() } {
                            Ok(handler) => handler,
                            Err(row) => row.dispatch(),
                        };
                        sibling!(target, r, ip, carried)
                    }
                    Step::Control(LaneControl::Edge(Edge::Leave)) => {
                        return exit(cx, LaneExit::At((ip) as usize))
                    }
                    Step::Control(LaneControl::Resumed(resumed)) => resume!(cx, resumed),
                    Step::Control(_) => {
                        sibling!(
                            const { row_miss::<FLAG>(LaneFields::<OP, FLAG>::OPCODE) }.dispatch(),
                            r,
                            ip,
                            view
                        )
                    }
                }
            }
        }
    };
}
