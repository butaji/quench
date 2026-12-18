// Named property store rows (`SetField`, `SetThisField`, `SetFieldStrict`, `SetThisFieldStrict`).
// Every site transition goes through const selectors in `generated_selectors.rs` so unrelated
// store sites never evaluate dead `lane_row!` or `row_set_field_classify` instantiations.

macro_rules! store_miss {
    ($op:ident, $flag:ident, $typed:ident, $r:ident, $ip:ident, $view:ident) => {{
        let script: *mut LaneContext = $view.memory.bytes.cast();
        if let Some(target) = const { store_miss_requicken_row::<$op, $flag, $typed>() } {
            if const { $flag == FLAG_UNREAD } {
                if let Some(proof) =
                    crate::dispatch_fast::proof::sites::prove_tracked_representations(script)
                {
                    requicken(
                        script,
                        $ip,
                        target,
                        crate::dispatch_fast::rewrite::Why::quicken(proof),
                    );
                }
            } else {
                requicken(
                    script,
                    $ip,
                    target,
                    crate::dispatch_fast::rewrite::Why::WIDEN,
                );
            }
        }
        sibling!(
            const { store_miss_target::<$op, $flag, $typed>() },
            $r,
            $ip,
            Carried::script_in(script, $view)
        )
    }};
}

macro_rules! store_plan {
    ($op:ident, $flag:ident, $typed:ident, $cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident, $frame:ident) => {{
        use quench_edge::LayoutId;

        let script: *mut LaneContext = $view.memory.bytes.cast();
        let general = if const { crate::dispatch_fast::store_formed_site($flag) } {
            typed_nil_store::<$typed>($r, $i)
                && typed_key_store_misses::<$typed>(
                    script,
                    $r,
                    $i,
                    const { is_this_store_row::<$op, $flag>() },
                    false,
                )
        } else {
            typed_key_store_misses::<$typed>(
                script,
                $r,
                $i,
                const { is_this_store_row::<$op, $flag>() },
                const { $flag == crate::dispatch_fast::ADD_SITE },
            )
        };
        if general {
            sibling!(
                general_step_in_lane,
                $r,
                $ip,
                Carried::script_in(script, $view)
            )
        }
        if const { is_this_store_row::<$op, $flag>() } {
            $frame.this = if const {
                $flag == FLAG_UNREAD || crate::dispatch_fast::store_formed_site($flag)
            } {
                $r.this()
            } else {
                unsafe { crate::dispatch_fast::fixed_this_in_lane($cx, $r) }
                    .unwrap_or(Value::DELETED)
            };
        }
        if const { !crate::dispatch_fast::store_formed_site($flag) } {
            $frame.stores = Some(FieldStores::of::<$typed>(script));
        }
        $frame.plan = Some(if const { $flag == crate::dispatch_fast::ADD_SITE } {
            RecordPlan::own_add()
        } else if const { $flag == crate::dispatch_fast::GENERAL_SITE } {
            RecordPlan::general_store()
        } else if const { $flag == crate::dispatch_fast::POLY_SITE } {
            let hint = $i.field_hint();
            RecordPlan::own_polymorphic(LayoutId::from_raw(hint.receiver), hint.staged_slot())
        } else if const { $flag == crate::dispatch_fast::CELL_STORE_SITE } {
            let hint = $i.field_hint();
            RecordPlan::cell_store(
                LayoutId::from_raw(hint.receiver),
                hint.staged_slot(),
                std::ptr::from_ref::<Vm>(unsafe { vm(script) }),
            )
        } else if const {
            $flag == crate::dispatch_fast::TRACKED_SITE
                || $flag == crate::dispatch_fast::NARROW_SITE
        } {
            let hint = $i.field_hint();
            RecordPlan::own_hinted(
                LayoutId::from_raw(hint.receiver),
                hint.staged_slot(),
                const { $flag == crate::dispatch_fast::NARROW_SITE },
            )
        } else {
            let hint = $i.field_hint();
            if const { crate::dispatch_fast::store_formed_site($flag) } {
                if hint.receiver == quench_runtime::vm::NO_FIELD_RECEIVER {
                    store_miss!($op, $flag, $typed, $r, $ip, $view)
                }
                unsafe {
                    std::hint::assert_unchecked(
                        quench_runtime::staged::ic::layout_form(LayoutId::from_raw(hint.receiver))
                            == const { crate::dispatch_fast::own_site_form($flag) },
                    )
                }
            }
            RecordPlan::own_store(LayoutId::from_raw(hint.receiver), hint.staged_slot())
        });
    }};
}

macro_rules! store_completed {
    ($op:ident, $flag:ident, $typed:ident, $cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident, $frame:ident) => {{
        use crate::dispatch_fast::operand_feedback::OperandKinds;
        use quench_edge::LayoutId;

        if unsafe { crate::dispatch_fast::operand_feedback::collects_feedback($cx) } {
            unsafe {
                crate::dispatch_fast::operand_feedback::note_element(
                    $cx,
                    $ip,
                    OperandKinds::NONE,
                    $r.get(Register::from_raw($i.a)),
                )
            };
        }
        let script: *mut LaneContext = $view.memory.bytes.cast();
        if let Some(hint) = $frame.stored {
            if const { $flag != crate::dispatch_fast::POLY_SITE } {
                set_field_hint($cx, $ip, hint);
            } else if $i.field_hint().receiver == quench_runtime::vm::NO_FIELD_RECEIVER {
                set_field_hint($cx, $ip, hint);
            }
            if let Some(tracked_row) = const { store_completed_tracked_row::<$op, $flag, $typed>() }
            {
                if unsafe { vm(script) }
                    .heap_reads()
                    .tracks_slot_representations()
                {
                    requicken(
                        $cx,
                        $ip,
                        tracked_row,
                        crate::dispatch_fast::rewrite::Why::WIDEN,
                    );
                }
            }
            if let Some(narrow_row) = const { store_completed_narrow_row::<$op, $flag, $typed>() } {
                if !unsafe { vm(script) }
                    .heap_reads()
                    .tracks_slot_representations()
                {
                    if const { $flag == FLAG_UNREAD } {
                        if let Some(proof) = crate::dispatch_fast::proof::sites::prove_narrow_layout(
                            unsafe { vm($cx) },
                            hint.receiver,
                        ) {
                            requicken(
                                $cx,
                                $ip,
                                narrow_row,
                                crate::dispatch_fast::rewrite::Why::quicken(proof),
                            );
                        }
                    } else {
                        let narrow = quench_runtime::tier_surface::layouts::auxiliary(
                            LayoutId::from_raw(hint.receiver),
                        ) & quench_runtime::value_vec::STORAGE_FORM
                            == quench_runtime::value_vec::NARROW_FORM;
                        if !narrow {
                            requicken(
                                $cx,
                                $ip,
                                narrow_row,
                                crate::dispatch_fast::rewrite::Why::WIDEN,
                            );
                        }
                    }
                }
            }
        }
        if let Some(cell_row) = const { store_completed_cell_row::<$op, $flag, $typed>() } {
            let layout = $frame
                .stored
                .map_or_else(|| $i.field_hint().receiver, |hint| hint.receiver);
            let cell = crate::dispatch_fast::proof::sites::prove_cell_store(
                script,
                $r.get(Register::from_raw($i.b)),
                $i.c,
                $frame.stored.is_some(),
                const { is_this_store_row::<$op, $flag>() },
            );
            if let Some(((layout, slot), proof)) = cell {
                set_record_hint($cx, $ip, quench_edge::ShapeId::from_raw(layout), slot);
                requicken(
                    $cx,
                    $ip,
                    cell_row,
                    crate::dispatch_fast::rewrite::Why::quicken(proof),
                );
            } else {
                crate::dispatch_fast::requicken_store_form::<$op>(
                    script,
                    $ip,
                    LayoutId::from_raw(layout),
                    $frame.stored.is_none(),
                );
            }
        }
        if let Some(retire_row) = const { store_completed_retire_row::<$op, $flag, $typed>() } {
            if $frame.stored.is_some() {
                requicken(
                    $cx,
                    $ip,
                    retire_row,
                    crate::dispatch_fast::rewrite::Why::WIDEN,
                );
            }
        }
        next!(script, $r, following($ip), Carried::script_in(script, $view))
    }};
}

macro_rules! define_store_row {
    ($name:ident, $trusts_this:expr) => {
        view_handler! {
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn $name<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(cx, r, ip, i, view) {
                let cx: *mut LaneContext = row_context::<OP>(cx);
                let Some(mut operation) = LaneFields::<OP, FLAG>(i).decode() else {
                    sibling!(general_step_in_lane, r, ip, view)
                };
                if const { FLAG == FLAG_ROOT } {
                    operation = operation.rooted();
                }
                let mut stage = Concrete::storing_in(unsafe { vm(view.memory.bytes.cast::<LaneContext>()) });
                let mut frame = row_frame::<OP, ACC, FLAG>(cx, r, ip, i, view);
                frame.trust_this = $trusts_this;
                store_plan!(OP, FLAG, TYPED, cx, r, ip, i, view, frame);
                let step = step_row::<OP, _>(&mut stage, &mut frame, operation);
                match step {
                    Step::Value(_) => store_completed!(OP, FLAG, TYPED, cx, r, ip, i, view, frame),
                    Step::Unresolved => store_miss!(OP, FLAG, TYPED, r, ip, view),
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
