// Named property read rows (`GetField`), split across private, general, cached, and planned
// fast handlers so non-matching sites instantiate neither dead misses nor `field_read_slow_row`.

macro_rules! property_miss {
    ($op:ident, $acc:ident, $flag:ident, $r:ident, $ip:ident, $i:ident, $view:ident) => {
        sibling!(
            property_miss_dispatch::<$op, $acc, $flag>($i),
            $r,
            $ip,
            Carried::script_in($view.memory.bytes.cast(), $view)
        )
    };
}

macro_rules! property_planned_setup {
    ($op:ident, $acc:ident, $flag:ident, $typed:ident, $script:ident, $cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident, $stage:ident, $frame:ident, $own:ident) => {{
        use quench_edge::LayoutId;

        if const { crate::dispatch_fast::math_site($flag) } {
            $frame.math = Some(MathCalls::of($script));
        }
        if const { $flag == crate::dispatch_fast::LOCAL_FIELD_SITE } {
            let bound = quench_runtime::staged::family_base::<_, quench_runtime::staged::ObjectRecords>(
                &mut $stage,
            );
            let hint = $i.field_hint();
            if bound == 0 || hint.receiver == quench_runtime::vm::NO_FIELD_RECEIVER {
                sibling!(
                    crate::dispatch_fast::local_field_miss,
                    $r,
                    $ip,
                    Carried::script_in($script, $view)
                )
            }
            $own = Some(quench_runtime::staged::property::OwnRead {
                layout: LayoutId::from_raw(hint.receiver),
                slot: hint.staged_slot(),
                form: None,
            });
        } else if const { crate::dispatch_fast::inherited_site($flag) } {
            let machine = unsafe { vm($script) };
            let others = const { crate::dispatch_fast::inherited_other_site($flag) };
            if (const { crate::dispatch_fast::own_site_this($flag) }
                || (const { crate::dispatch_fast::runtime_base($flag) }
                    && $i.b == quench_runtime::bytecode::FieldBase::THIS.0))
            {
                $frame.this = $r.this();
            }
            let other = if others {
                Some(std::ptr::from_ref::<Vm>(machine))
            } else {
                None
            };
            $frame.plan = Some(RecordPlan::held($i.baked_layout(), $i.mode, other));
        } else if const {
            crate::dispatch_fast::nested_site($flag) || crate::dispatch_fast::sink_site($flag)
        } {
            let machine = unsafe { vm($script) };
            if const {
                $flag != crate::dispatch_fast::NESTED_SITE && !crate::dispatch_fast::sink_site($flag)
            } {
                let hint = $i.field_hint();
                let (layout, slot, base) = crate::dispatch_fast::nested_mode_parts($i.mode);
                if base == quench_runtime::bytecode::FieldBase::THIS {
                    $frame.this = $r.this();
                }
                let forms = const { crate::dispatch_fast::nested_hop_forms($flag) };
                $frame.plan = Some(RecordPlan::nested_formed(
                    (hint.receiver, hint.staged_slot(), forms[0]),
                    (layout, slot, forms[1]),
                    base,
                ));
            } else {
                let code = unsafe { &*(*$script).code };
                let site = unsafe { code.field_sites.get_unchecked($i.imm() as usize) };
                let Some((_, cache)) = site.second else {
                    property_miss!($op, $acc, $flag, $r, $ip, $i, $view)
                };
                let entry = machine.field_cache_entry(cache);
                let hint = $i.field_hint();
                if entry.holder != quench_runtime::vm::NO_FIELD_HOLDER
                    || entry.receiver == quench_runtime::vm::NO_FIELD_RECEIVER
                    || hint.receiver == quench_runtime::vm::NO_FIELD_RECEIVER
                {
                    property_miss!($op, $acc, $flag, $r, $ip, $i, $view)
                }
                if const { crate::dispatch_fast::sink_site($flag) } {
                    if site.sink.is_none()
                        || machine.reads_function_info(site.first.0)
                        || site
                            .second
                            .is_some_and(|(atom, _)| machine.reads_function_info(atom))
                    {
                        property_miss!($op, $acc, $flag, $r, $ip, $i, $view)
                    }
                    $frame.this = $r.this();
                    $frame.stores = Some(FieldStores::of::<$typed>($script));
                }
                if site.base == quench_runtime::bytecode::FieldBase::THIS {
                    $frame.this = $r.this();
                }
                let forms = const { crate::dispatch_fast::nested_hop_forms($flag) };
                $frame.plan = Some(RecordPlan::nested(
                    (hint.receiver, hint.staged_slot(), forms[0]),
                    (entry.receiver, entry.staged_slot(), forms[1]),
                    site.base,
                ));
            }
        } else if const { crate::dispatch_fast::returning_field_site($flag) } {
            let bound = quench_runtime::staged::family_base::<_, quench_runtime::staged::ObjectRecords>(
                &mut $stage,
            );
            if bound == 0 {
                property_miss!($op, $acc, $flag, $r, $ip, $i, $view)
            }
            if const { crate::dispatch_fast::own_site_this($flag) } {
                $frame.this = $r.this();
            }
            let hint = $i.field_hint();
            $own = Some(quench_runtime::staged::property::OwnRead {
                layout: LayoutId::from_raw(hint.receiver),
                slot: hint.staged_slot(),
                form: None,
            });
        } else if const { crate::dispatch_fast::cell_own_site($flag) } {
            let machine = unsafe { vm($script) };
            if const { crate::dispatch_fast::own_site_this($flag) } {
                $frame.this = $r.this();
            }
            let hint = $i.field_hint();
            let form = const { crate::dispatch_fast::own_site_form($flag) };
            $frame.plan = Some(if form == HINTED_FORM {
                RecordPlan::own_other(
                    LayoutId::from_raw(hint.receiver),
                    hint.staged_slot(),
                    std::ptr::from_ref::<Vm>(machine),
                )
            } else {
                RecordPlan::own_other_formed(
                    LayoutId::from_raw(hint.receiver),
                    form & !quench_runtime::staged::TAGGED_SLOTS,
                    hint.staged_slot(),
                    std::ptr::from_ref::<Vm>(machine),
                )
            });
        } else if const { crate::dispatch_fast::own_constant_site($flag) } {
            let machine = unsafe { vm($script) };
            let Some((object, value)) = machine.own_constant_word_operands($i.call_link.get()) else {
                property_miss!($op, $acc, $flag, $r, $ip, $i, $view)
            };
            $frame.plan = Some(RecordPlan::own_constant(object, value));
        } else if const { crate::dispatch_fast::length_site($flag) } {
            let machine = unsafe { vm($script) };
            $frame.plan = Some(RecordPlan::length(
                if const { $flag == crate::dispatch_fast::ARRAY_LENGTH_SITE } {
                    bind_arenas(&mut $stage, machine);
                    quench_runtime::staged::ic::IcOp::ArrayLength
                } else {
                    quench_runtime::staged::ic::IcOp::StringLength
                },
            ));
        } else if const { crate::dispatch_fast::host_read_site($flag) } {
            $frame.geometry = Some(GeometrySteps::of($script));
            $frame.plan = Some(RecordPlan::host_read(
                if const { $flag == crate::dispatch_fast::TYPED_LENGTH_SITE } {
                    quench_runtime::staged::property::DirectRead::LENGTH
                } else {
                    quench_runtime::staged::property::DirectRead::geometry(Atom::from_raw($i.imm()))
                },
            ));
        } else if const { crate::dispatch_fast::getter_site($flag) } {
            let _machine = unsafe { vm($script) };
            if const { crate::dispatch_fast::own_site_this($flag) } {
                $frame.this = $r.this();
            }
            $frame.plan = Some(RecordPlan::getter($i.baked_layout(), $i.mode as u16));
        } else if const { $flag == crate::dispatch_fast::STRING_SITE } {
            $frame.plan = Some(RecordPlan::held_string($i.mode));
        } else if const { $flag == crate::dispatch_fast::NUMBER_SITE } {
            $frame.plan = Some(RecordPlan::held_number($i.mode));
        } else if const { crate::dispatch_fast::entry_site($flag) } {
            let _machine = unsafe { vm($script) };
            if (const { crate::dispatch_fast::own_site_this($flag) }
                || (const { crate::dispatch_fast::runtime_base($flag) }
                    && $i.b == quench_runtime::bytecode::FieldBase::THIS.0))
            {
                $frame.this = $r.this();
            }
            $frame.entries = Some(EntryReads::of($script, $ip));
            $frame.plan = Some(
                if const { $flag == crate::dispatch_fast::POLYMORPHIC_SITE } {
                    let hint = $i.field_hint();
                    RecordPlan::polymorphic(LayoutId::from_raw(hint.receiver), hint.staged_slot())
                } else {
                    RecordPlan::entry(const { crate::dispatch_fast::entry_kind($flag) })
                },
            );
        } else if const { crate::dispatch_fast::held_site($flag) } {
            let machine = unsafe { vm($script) };
            if (const { crate::dispatch_fast::own_site_this($flag) }
                || (const { crate::dispatch_fast::runtime_base($flag) }
                    && $i.b == quench_runtime::bytecode::FieldBase::THIS.0))
            {
                $frame.this = $r.this();
            }
            let other = if const { crate::dispatch_fast::held_other_site($flag) } {
                Some(std::ptr::from_ref::<Vm>(machine))
            } else {
                None
            };
            $frame.plan = Some(RecordPlan::held($i.baked_layout(), $i.mode, other));
        } else {
            let bound = quench_runtime::staged::family_base::<_, quench_runtime::staged::ObjectRecords>(
                &mut $stage,
            );
            if const { crate::dispatch_fast::own_site_form($flag) == HINTED_FORM } {
                if bound == 0 {
                    if (const { crate::dispatch_fast::own_site_this($flag) }
                        || (const { crate::dispatch_fast::runtime_base($flag) }
                            && $i.b == quench_runtime::bytecode::FieldBase::THIS.0))
                    {
                        sibling!(
                            row_get_field_own_refresh::<true>,
                            $r,
                            $ip,
                            Carried::script_in($script, $view)
                        )
                    }
                    sibling!(
                        row_get_field_own_refresh::<false>,
                        $r,
                        $ip,
                        Carried::script_in($script, $view)
                    )
                }
            }
            debug_assert_ne!(bound, 0, "an own-field row runs over bound object records");
            if (const { crate::dispatch_fast::own_site_this($flag) }
                || (const { crate::dispatch_fast::runtime_base($flag) }
                    && $i.b == quench_runtime::bytecode::FieldBase::THIS.0))
            {
                $frame.this = $r.this();
            }
            let hint = $i.field_hint();
            let form = const { crate::dispatch_fast::own_site_form($flag) };
            let fixed = (form != HINTED_FORM).then_some(form & !quench_runtime::staged::TAGGED_SLOTS);
            $own = Some(quench_runtime::staged::property::OwnRead {
                layout: LayoutId::from_raw(hint.receiver),
                slot: hint.staged_slot(),
                form: fixed,
            });
        }
    }};
}

macro_rules! define_property_rows {
    ($private:ident, $general:ident, $cached:ident, $planned:ident, $trusts_this:expr) => {
        view_handler! {
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn $private<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(cx, r, ip, i, view) {
                let _ = row_context::<OP>(cx);
                if let Some(value) = unsafe { vm(view.memory.bytes.cast::<LaneContext>()) }
                    .hinted_private_field(
                        i.field_hint(),
                        if const { crate::dispatch_fast::own_site_this(FLAG) } {
                            r.this()
                        } else {
                            r.get(Register::from_raw(i.b))
                        },
                        Atom::from_raw(i.imm()),
                    )
                {
                    r.set(Register::from_raw(i.a), value);
                    next!(
                        view.memory.bytes.cast::<LaneContext>(),
                        r,
                        following(ip),
                        Carried::script_in(view.memory.bytes.cast::<LaneContext>(), view)
                    )
                }
                sibling!(field_read_slow_row::<OP, ACC, FLAG>, r, ip, view)
            }
        }

        view_handler! {
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn $general<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(cx, r, ip, i, view) {
                let _ = row_context::<OP>(cx);
                sibling!(field_read_slow_row::<OP, ACC, FLAG>, r, ip, view)
            }
        }

        view_handler! {
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn $cached<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(cx, r, ip, i, view) {
                let _ = row_context::<OP>(cx);
                let script: *mut LaneContext = view.memory.bytes.cast();
                let receiver = if const { crate::dispatch_fast::own_site_this(FLAG) } {
                    r.this()
                } else {
                    r.get(Register::from_raw(i.b))
                };
                if receiver.is_deleted() {
                    property_miss!(OP, ACC, FLAG, r, ip, i, view)
                }
                // SAFETY: the context's program outlives the lane run.
                let code = unsafe { &*(*script).code };
                let read = LaneFrame::<ACC>::cached_read(
                    script,
                    code,
                    receiver,
                    Atom::from_raw(i.imm()),
                    i.c,
                    0,
                );
                match read {
                    Some(value) => {
                        r.set(Register::from_raw(i.a), value);
                        next!(script, r, following(ip), Carried::script_in(script, view))
                    }
                    None => property_miss!(OP, ACC, FLAG, r, ip, i, view),
                }
            }
        }

        view_handler! {
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn $planned<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(cx, r, ip, i, view) {
                let cx: *mut LaneContext = row_context::<OP>(cx);
                let flags = if const { crate::dispatch_fast::returning_field_site(FLAG) } {
                    quench_runtime::bytecode::RETURN_REGISTER
                } else {
                    0
                };
                unsafe {
                    if const { !crate::dispatch_fast::sink_site(FLAG) } {
                        std::hint::assert_unchecked(
                            i.a & !flags <= quench_runtime::bytecode::REGISTER_MASK,
                        );
                    }
                    if (const { crate::dispatch_fast::own_site_this(FLAG) }
                        || (const { crate::dispatch_fast::runtime_base(FLAG) }
                            && i.b == quench_runtime::bytecode::FieldBase::THIS.0))
                    {
                        std::hint::assert_unchecked(
                            i.b == quench_runtime::bytecode::FieldBase::THIS.0,
                        );
                    } else if const { crate::dispatch_fast::nested_site(FLAG) } {
                        std::hint::assert_unchecked(
                            i.b == quench_runtime::bytecode::FieldBase::NESTED && i.c == 0,
                        );
                    } else if const {
                        !crate::dispatch_fast::nested_site(FLAG)
                            && !crate::dispatch_fast::sink_site(FLAG)
                            && FLAG != crate::dispatch_fast::LOCAL_FIELD_SITE
                    } {
                        std::hint::assert_unchecked(i.b <= quench_runtime::bytecode::REGISTER_MASK);
                    }
                }
                if const {
                    LaneFields::<OP, FLAG>::OPCODE
                        .result_layout()
                        .allowed_flags()
                        != 0
                        && !crate::dispatch_fast::sink_site(FLAG)
                        && !local_result_site(OP, FLAG)
                        && !(OP == crate::dispatch_fast::FIELD_LEAF_READ
                            && crate::dispatch_fast::returning_field_site(FLAG))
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
                let mut own = None;
                let script: *mut LaneContext = view.memory.bytes.cast();
                debug_assert_eq!(script, cx, "a JavaScript view carries its context");
                property_planned_setup!(
                    OP, ACC, FLAG, TYPED, script, cx, r, ip, i, view, stage, frame, own
                );
                let step = (const { select_property_read_step::<ACC, FLAG>() })(
                    &mut stage,
                    &mut frame,
                    operation,
                    own,
                );
                match step {
                    Step::Value(value) => {
                        let value = Value::from_bits(value);
                        if const { crate::dispatch_fast::returning_field_site(FLAG) } {
                            lane_return_value!(
                                script,
                                ip,
                                value,
                                crate::dispatch_fast::returning_leaf(FLAG)
                            )
                        } else if const { crate::dispatch_fast::sink_site(FLAG) } {
                            let Some(site) = crate::dispatch_fast::sink_operands(script, i) else {
                                sibling!(
                                    crate::dispatch_fast::row_get_field_sink,
                                    r,
                                    ip,
                                    Carried::script_in(script, view)
                                )
                            };
                            if quench_runtime::staged::property::PropertyFrame::sink_store(
                                &mut frame,
                                &mut stage,
                                site,
                                value.to_bits(),
                            )
                            .is_none()
                            {
                                sibling!(
                                    crate::dispatch_fast::row_get_field_sink,
                                    r,
                                    ip,
                                    Carried::script_in(script, view)
                                )
                            }
                            r.set(
                                quench_runtime::bytecode::Register::from_raw(
                                    i.a & quench_runtime::bytecode::REGISTER_MASK,
                                ),
                                value,
                            );
                            next!(script, r, following(ip), Carried::script_in(script, view))
                        } else {
                            let destination = if const { crate::dispatch_fast::own_replaces_base(FLAG) } {
                                debug_assert_eq!(i.a, i.b);
                                i.b
                            } else {
                                i.a
                            };
                            r.set(Register::from_raw(destination), value);
                            if const { crate::dispatch_fast::math_site(FLAG) } {
                                let resume =
                                    crate::dispatch_fast::native_calls::math_row_resume::<_, FLAG>(
                                        &mut frame,
                                        &mut stage,
                                        r,
                                        ip,
                                        value.to_bits(),
                                    );
                                next!(script, r, resume, Carried::script_in(script, view))
                            } else {
                                next!(script, r, following(ip), Carried::script_in(script, view))
                            }
                        }
                    }
                    Step::Unresolved => property_miss!(OP, ACC, FLAG, r, ip, i, view),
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
