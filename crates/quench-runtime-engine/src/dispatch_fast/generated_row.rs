// The body of `generated_row`, included once per shard module (`lane_frame::generated_rows_*`,
// `generated_row_handler`): each module is its own codegen unit.
use crate::dispatch_fast::operand_feedback::OperandKinds;

include!("generated_row_store_miss.rs");
include!("generated_row_store.rs");
view_handler! {
    /// The lane handler of every opcode `admits_row` admits, generated from its staged row
    /// rather than written: the record decodes by the row family's one decoder
    /// (`Operation::decode_flow`), the row steps on `Concrete` over the lane's frame, and the
    /// step picks the continuation. `OP` and `ACC` are static, so rustc folds the decode and the
    /// row to the residual a hand-written handler would be (Futamura's first projection).
    pub(crate) fn generated_row<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(cx, r, ip, i, view) {
        let cx: *mut LaneContext = row_context::<OP>(cx);
        // Where a planned named read misses (`property_miss_of`): the own read past its record's hint,
        // which reads through the site's cache and rebinds the hint; a held read, the site's holder entry.
        macro_rules! property_miss { () => {
            sibling!(property_miss_of::<OP, ACC, FLAG>(reads_this::<FLAG>(i)).dispatch(), r, ip, Carried::script_in(view.memory.bytes.cast(), view))
        } }
        if const { FLAG == FLAG_SET && ACC == ACC_NONE
            && quench_runtime::staged::element_write_family(LaneFields::<OP>::OPCODE) } {
            if let Err(miss) = span_store::<OP>(cx, r, ip, i, view, None, false, || TYPED) {
                sibling!(miss, r, ip, Carried::script_in(cx, view))
            }
            next!(cx, r, following(ip), view)
        } else if const { LaneFields::<OP, FLAG>::FLAG_ROLE && FLAG == FLAG_UNREAD } {
            let (flagged, proof) = crate::dispatch_fast::proof::sites::prove_flag_row(
                i.imm(),
                lane_row!(generated_row; OP, ACC, FLAG_SET, TYPED),
                lane_row!(generated_row; OP, ACC, FLAG_CLEAR, TYPED),
            );
            requicken(cx, ip, flagged, crate::dispatch_fast::rewrite::Why::quicken(proof));
            sibling!(flagged.dispatch(), r, ip, view)
        } else if const { is_property_read_row::<OP, FLAG>() && crate::dispatch_fast::private_field_site(FLAG) } {
            if let Some(value) = unsafe { vm(view.memory.bytes.cast::<LaneContext>()) }.hinted_private_field(
                i.field_hint(),
                if const { crate::dispatch_fast::own_site_this(FLAG) } { r.this() } else { r.get(Register::from_raw(i.b)) },
                Atom::from_raw(i.imm()),
            ) {
                r.set(Register::from_raw(i.a), value);
                next!(view.memory.bytes.cast::<LaneContext>(), r, following(ip), Carried::script_in(view.memory.bytes.cast::<LaneContext>(), view))
            }
            sibling!(field_read_slow_row::<OP, ACC, FLAG>, r, ip, view)
        } else if const { is_property_read_row::<OP, FLAG>() && crate::dispatch_fast::general_site(FLAG) } {
            sibling!(field_read_slow_row::<OP, ACC, FLAG>, r, ip, view)
        } else if const { is_property_read_row::<OP, FLAG>() && crate::dispatch_fast::cached_field_site(FLAG) } {
            let script: *mut LaneContext = view.memory.bytes.cast();
            // The base: `this` for a `this` site, else the register the record names.
            let receiver = if const { crate::dispatch_fast::own_site_this(FLAG) } { r.this() } else { r.get(Register::from_raw(i.b)) };
            // A deleted `this` is no object for a cached read; the general read takes it as before.
            if receiver.is_deleted() { property_miss!() }
            // SAFETY: the context's program outlives the lane run.
            let code = unsafe { &*(*script).code };
            let read = LaneFrame::<ACC>::cached_read(script, code, receiver, Atom::from_raw(i.imm()), i.c, 0);
            match read {
                Some(value) => {
                    r.set(Register::from_raw(i.a), value);
                    next!(script, r, following(ip), Carried::script_in(script, view))
                }
                None => property_miss!(),
            }
        } else {
        if const { is_property_read_row::<OP, FLAG>() } {
            // A returning site's result carries its return; no other read's carries a flag: a record with
            // other flags holds the general step from its edge on (`derive_lane_view`, `requicken`).
            let flags = if const { crate::dispatch_fast::returning_field_site(FLAG) } { quench_runtime::bytecode::RETURN_REGISTER } else { 0 };
            // The site fact names the base (`own_site`), `this` or a register: stated so the decode folds.
            unsafe {
                if const { !crate::dispatch_fast::sink_site(FLAG) } {
                    std::hint::assert_unchecked(i.a & !flags <= quench_runtime::bytecode::REGISTER_MASK);
                }
                if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) {
                    std::hint::assert_unchecked(i.b == quench_runtime::bytecode::FieldBase::THIS.0);
                } else if const { crate::dispatch_fast::nested_site(FLAG) } {
                    // A nested record's lookup is its site (`set_field_lookup_site`): `b` names the nested base, `c` is zero.
                    std::hint::assert_unchecked(i.b == quench_runtime::bytecode::FieldBase::NESTED && i.c == 0);
                } else if const { !crate::dispatch_fast::nested_site(FLAG) && !crate::dispatch_fast::sink_site(FLAG) && FLAG != crate::dispatch_fast::LOCAL_FIELD_SITE } {
                    // A nested read's base is its site's, not the record's operand; a local's, its slot's.
                    std::hint::assert_unchecked(i.b <= quench_runtime::bytecode::REGISTER_MASK);
                }
            }
        }
        if const { element_row(LaneFields::<OP, FLAG>::OPCODE) } {
            // A keyed read's row is installed for a register base and key without result flags
            // (`element_read_row`), a keyed write's operands are three registers, as the
            // handlers these rows replaced read them: stated so the decode's operand tests fold.
            unsafe {
                std::hint::assert_unchecked(i.a <= quench_runtime::bytecode::REGISTER_MASK);
                std::hint::assert_unchecked(i.b <= quench_runtime::bytecode::REGISTER_MASK);
                std::hint::assert_unchecked(i.c <= quench_runtime::bytecode::REGISTER_MASK);
            }
        }
        // A record whose result carries flags holds the general step from its edge on (`derive_lane_view`,
        // `requicken`): this row's result is a register, stated so the decode's tests fold.
        if const { LaneFields::<OP, FLAG>::OPCODE.result_layout().allowed_flags() != 0 && !crate::dispatch_fast::sink_site(FLAG)
            && !local_result_site(OP, FLAG)
            && !(OP == crate::dispatch_fast::FIELD_LEAF_READ && crate::dispatch_fast::returning_field_site(FLAG)) } {
            unsafe { std::hint::assert_unchecked(i.a <= quench_runtime::bytecode::REGISTER_MASK) }
        }
        // The row family's decoder, a constant of the instantiation, so only its arm is compiled.
        let fields = LaneFields::<OP, FLAG>(i);
        // `if const`, not `match const`: rustc compiles only a taken `if const` branch, so each
        // instantiation holds its one decoder (a `match` on a constant compiles every arm).
        // A superinstruction's pair decodes from its parts in the program's table (`super_parts_in_lane`).
        let decoded = (if const { quench_runtime::staged::super_const_array_family(LaneFields::<OP, FLAG>::OPCODE) } {
            Operation::decode_literal_with(quench_runtime::staged::Fields::wide(fields), unsafe { crate::dispatch_fast::super_parts_in_lane(cx, i.imm() as usize) }, || ())
        } else {
            fields.decode()
        })
        .map(|operation| if const { FLAG == FLAG_ROOT } { operation.rooted() } else { operation });
        let Some(operation) = decoded else { sibling!(general_step_in_lane, r, ip, view) };
        let mut stage = if const { is_store_row::<OP, FLAG>() } {
            // A store's gate reads the heap's barrier state (`Stage::store_gate`).
            Concrete::storing_in(unsafe { vm(view.memory.bytes.cast::<LaneContext>()) })
        } else { read_stage(cx) };
        let mut frame = row_frame::<OP, ACC, FLAG>(cx, r, ip, i, view);
        frame.trust_this = TRUSTS_THIS;
        let mut own = None;
        // A numeric local target: the frame's slot the value moves to, and the register of that number the
        // row writes, put back once it has (`FLAG_LOCAL_RESULT`). A record outside a frame run takes the
        // general step.
        let local = if const { local_result_site(OP, FLAG) } {
            let register = quench_runtime::bytecode::Register::from_raw(i.a & quench_runtime::bytecode::REGISTER_MASK);
            let Some(slot) = (unsafe { crate::dispatch_fast::numeric_local_slot(cx, register.raw()) }) else {
                sibling!(general_step_in_lane, r, ip, view)
            };
            Some((register, slot, r.get(register)))
        } else { None };
        if const { crate::dispatch_fast::typed_site_kind(FLAG).is_some() } {
            // The element kind the row's site fixes (`requicken_typed`), so no access dispatches on
            // it, and the typed array records the view proof reads.
            let index = const {
                match crate::dispatch_fast::typed_site_kind(FLAG) {
                    Some(index) => index,
                    None => 0,
                }
            };
            let script: *mut LaneContext = view.memory.bytes.cast();
            frame.typed = Some((quench_runtime::staged::typed_elements::native_kind_at(index),
                unsafe { vm(script) }.heap_reads().typed_view_directory()));
        }
        if const { is_store_row::<OP, FLAG>() } {
            store_plan!(OP, FLAG, cx, r, ip, i, view, frame);
        } else if const { is_property_read_row::<OP, FLAG>() } {
            // The record's plan: its own-field hint over the object records the lane bound; an
            // unbound table is the miss's to bind.
            // A JavaScript view carries its context (`script_handler!`); an own-field row is
            // installed only where the heap reserves the object records (`row_get_field_own_refresh`).
            let script: *mut LaneContext = view.memory.bytes.cast();
            debug_assert_eq!(script, cx, "a JavaScript view carries its context");
            if const { crate::dispatch_fast::math_site(FLAG) } {
                // The Math call the read's value feeds, computed by the VM's functions (`PropertyFrame::math_call`).
                frame.math = Some(MathCalls::of(script));
            }
            if const { FLAG == crate::dispatch_fast::LOCAL_FIELD_SITE } {
                // A local's read through the own-field hint its record holds (`local_field_handler`): the hint's
                // layout over the bound object records. An unbound table or hint leaves to the local's miss.
                let bound = quench_runtime::staged::family_base::<_, quench_runtime::staged::ObjectRecords>(&mut stage);
                let hint = i.field_hint();
                if bound == 0 || hint.receiver == quench_runtime::vm::NO_FIELD_RECEIVER {
                    sibling!(crate::dispatch_fast::local_field_miss, r, ip, Carried::script_in(script, view))
                }
                own = Some(quench_runtime::staged::property::OwnRead { layout: LayoutId::from_raw(hint.receiver), slot: hint.staged_slot(), form: None });
            } else if const { crate::dispatch_fast::inherited_site(FLAG) } {
                // A read through the record's inherited hint (`IcOp::Held` over the layout its proof
                // last answered); at the other site, of any receiver's object part.
                let machine = unsafe { vm(script) };
                let others = const { crate::dispatch_fast::inherited_other_site(FLAG) };
                if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) { frame.this = r.this(); }
                let other = if others { Some(std::ptr::from_ref::<Vm>(machine)) } else { None };
                frame.plan = Some(RecordPlan::held(i.baked_layout(), i.mode, other));
            } else if const { crate::dispatch_fast::nested_site(FLAG) || crate::dispatch_fast::sink_site(FLAG) } {
                // A nested read's two own hops: the record's hint is the first step's layout and
                // slot, the site's second entry the second, both primary own entries; the base is
                // the site's (`PropertyFrame::nested_base`). A hop the record does not hold misses.
                let machine = unsafe { vm(script) };
                if const { FLAG != crate::dispatch_fast::NESTED_SITE && !crate::dispatch_fast::sink_site(FLAG) } {
                    // A formed instance's hops are its record's (`requicken_nested`): the hint the first,
                    // `mode` the second and the base. Their guards are the check, so nothing is looked up.
                    let hint = i.field_hint();
                    let (layout, slot, base) = crate::dispatch_fast::nested_mode_parts(i.mode);
                    if base == quench_runtime::bytecode::FieldBase::THIS { frame.this = r.this(); }
                    let forms = const { crate::dispatch_fast::nested_hop_forms(FLAG) };
                    frame.plan = Some(RecordPlan::nested_formed((hint.receiver, hint.staged_slot(), forms[0]), (layout, slot, forms[1]), base));
                } else {
                let code = unsafe { &*(*script).code };
                let site = unsafe { code.field_sites.get_unchecked(i.imm() as usize) };
                let Some((_, cache)) = site.second else { property_miss!() };
                let entry = machine.field_cache_entry(cache);
                let hint = i.field_hint();
                if entry.holder != quench_runtime::vm::NO_FIELD_HOLDER || entry.receiver == quench_runtime::vm::NO_FIELD_RECEIVER
                    || hint.receiver == quench_runtime::vm::NO_FIELD_RECEIVER {
                    property_miss!()
                }
                if const { crate::dispatch_fast::sink_site(FLAG) } {
                    // The store's operands are the site's, and the names the reads make decline to the
                    // general path (`Vm::reads_function_info`); the store is to the frame's `this`.
                    if site.sink.is_none() || machine.reads_function_info(site.first.0)
                        || site.second.is_some_and(|(atom, _)| machine.reads_function_info(atom)) {
                        property_miss!()
                    }
                    frame.this = r.this();
                    frame.stores = Some(FieldStores::of::<TYPED>(script));
                }
                if site.base == quench_runtime::bytecode::FieldBase::THIS { frame.this = r.this(); }
                let forms = const { crate::dispatch_fast::nested_hop_forms(FLAG) };
                frame.plan = Some(RecordPlan::nested((hint.receiver, hint.staged_slot(), forms[0]), (entry.receiver, entry.staged_slot(), forms[1]), site.base));
                }
            } else if const { crate::dispatch_fast::returning_field_site(FLAG) } {
                // A returning own read of the record's hint (`RecordPlan::own`); the lane's unbound
                // object records are the miss's to bind.
                let bound = quench_runtime::staged::family_base::<_, quench_runtime::staged::ObjectRecords>(&mut stage);
                if bound == 0 { property_miss!() }
                if const { crate::dispatch_fast::own_site_this(FLAG) } { frame.this = r.this(); }
                let hint = i.field_hint();
                own = Some(quench_runtime::staged::property::OwnRead { layout: LayoutId::from_raw(hint.receiver), slot: hint.staged_slot(), form: None });
            } else if const { crate::dispatch_fast::cell_own_site(FLAG) } {
                // A receiver outside the object records (a function) by its layout id; a direct
                // object, should the site meet one, through the bound records.
                let machine = unsafe { vm(script) };
                // The live record table: a direct object receiver proves it reserved.
                if const { crate::dispatch_fast::own_site_this(FLAG) } { frame.this = r.this(); }
                let hint = i.field_hint();
                // A fixed form is the hint layout's own (the decision chose the row by it).
                let form = const { crate::dispatch_fast::own_site_form(FLAG) };
                frame.plan = Some(if form == HINTED_FORM {
                    RecordPlan::own_other(LayoutId::from_raw(hint.receiver), hint.staged_slot(), std::ptr::from_ref::<Vm>(machine))
                } else {
                    RecordPlan::own_other_formed(LayoutId::from_raw(hint.receiver), form & !quench_runtime::staged::TAGGED_SLOTS, hint.staged_slot(), std::ptr::from_ref::<Vm>(machine))
                });
            } else if const { crate::dispatch_fast::own_constant_site(FLAG) } {
                // One object's own constant: its record's address, then its value.
                let machine = unsafe { vm(script) };
                let Some((object, value)) = machine.own_constant_word_operands(i.call_link.get()) else { property_miss!() };
                frame.plan = Some(RecordPlan::own_constant(object, value));
            } else if const { crate::dispatch_fast::length_site(FLAG) } {
                // A register's `length`: an array's or a string's, as the site's tier decided.
                let machine = unsafe { vm(script) };
                frame.plan = Some(RecordPlan::length(if const { FLAG == crate::dispatch_fast::ARRAY_LENGTH_SITE } {
                    bind_arenas(&mut stage, machine);
                    quench_runtime::staged::ic::IcOp::ArrayLength
                } else {
                    quench_runtime::staged::ic::IcOp::StringLength
                }));
            } else if const { crate::dispatch_fast::host_read_site(FLAG) } {
                // A read the VM's geometry or length answers from the receiver's word (`FieldPlan::Length`,
                // `FieldPlan::Geometry`): the frame's host steps make the answer, no record is addressed.
                frame.geometry = Some(GeometrySteps::of(script));
                frame.plan = Some(RecordPlan::host_read(if const { FLAG == crate::dispatch_fast::TYPED_LENGTH_SITE } {
                    quench_runtime::staged::property::DirectRead::LENGTH
                } else {
                    quench_runtime::staged::property::DirectRead::geometry(Atom::from_raw(i.imm()))
                }));
            } else if const { crate::dispatch_fast::getter_site(FLAG) } {
                // A read that met a getter whose hint returns an own field of the receiver
                // (`IcOp::GetterOwn`): the layout and slot the record baked (`bake_hint_answer`); else the
                // getter's refresh, which makes the hint.
                let machine = unsafe { vm(script) };
                if const { crate::dispatch_fast::own_site_this(FLAG) } { frame.this = r.this(); }
                frame.plan = Some(RecordPlan::getter(i.baked_layout(), i.mode as u16));
            } else if const { FLAG == crate::dispatch_fast::STRING_SITE } {
                // A string receiver's read through the `String.prototype` answer baked into the record at
                // install (`hold_primitive_answer`); its hint's retirement takes the record off this row.
                frame.plan = Some(RecordPlan::held_string(i.mode));
            } else if const { FLAG == crate::dispatch_fast::NUMBER_SITE } {
                // A number receiver's read through the `Number.prototype` answer baked into the record at
                // install (`hold_primitive_answer`); its hint's retirement takes the record off this row.
                frame.plan = Some(RecordPlan::held_number(i.mode));
            } else if const { crate::dispatch_fast::entry_site(FLAG) } {
                // A read the VM's entry lookup answers (`EntryReads`): the polymorphic read's own hint first
                // (`RecordPlan::polymorphic`), the other entries alone.
                let machine = unsafe { vm(script) };
                if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) { frame.this = r.this(); }
                frame.entries = Some(EntryReads::of(script, ip));
                frame.plan = Some(if const { FLAG == crate::dispatch_fast::POLYMORPHIC_SITE } {
                    let hint = i.field_hint();
                    RecordPlan::polymorphic(LayoutId::from_raw(hint.receiver), hint.staged_slot())
                } else {
                    RecordPlan::entry(const { crate::dispatch_fast::entry_kind(FLAG) })
                });
            } else if const { crate::dispatch_fast::held_site(FLAG) } {
                // A read through the record's prototype hint (`IcOp::Held`): the hint's operands,
                // where the lane bound its records and the hint is the read's; else the hint's own
                // read of any receiver, which refreshes it.
                let machine = unsafe { vm(script) };
                if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) { frame.this = r.this(); }
                // A direct object's record is addressed in the table after its family test; at the
                // held-other site, any other receiver's object part is resolved out of line.
                let other = if const { crate::dispatch_fast::held_other_site(FLAG) } { Some(std::ptr::from_ref::<Vm>(machine)) } else { None };
                frame.plan = Some(RecordPlan::held(i.baked_layout(), i.mode, other));
            } else {
            let bound = quench_runtime::staged::family_base::<_, quench_runtime::staged::ObjectRecords>(&mut stage);
            if const { crate::dispatch_fast::own_site_form(FLAG) == HINTED_FORM } {
                // The form of no particular hint is the row a site starts on, before the heap reserves
                // its object records: its first miss finds them unreserved.
                if bound == 0 {
                    if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) {
                        sibling!(row_get_field_own_refresh::<true>, r, ip, Carried::script_in(script, view))
                    }
                    sibling!(row_get_field_own_refresh::<false>, r, ip, Carried::script_in(script, view))
                }
            }
            debug_assert_ne!(bound, 0, "an own-field row runs over bound object records");
            if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) { frame.this = r.this(); }
            let hint = i.field_hint();
            let form = const { crate::dispatch_fast::own_site_form(FLAG) };
            let fixed = (form != HINTED_FORM).then_some(form & !quench_runtime::staged::TAGGED_SLOTS);
            // A fixed form is the hint's layout's own (`own_formed_handler` chose the row by it): the
            // plan carries it, so the read takes it as a constant, not from the layout table.
            own = Some(quench_runtime::staged::property::OwnRead { layout: LayoutId::from_raw(hint.receiver), slot: hint.staged_slot(), form: fixed });
            }
        }
        // An arithmetic row completes a double, an int32 overflow and a `% 0` itself, so no miss sees them: it
        // notes its operand pair where the step left int32 (`note_unless_int32`), read before the step writes.
        // A `FLAG_REGISTERS` record's operands are two registers, read without the operand-kind decode.
        let operands = if const { is_notes_row::<OP, FLAG>() && FLAG == FLAG_REGISTERS } {
            (r.get(Register::from_raw(i.b & quench_runtime::bytecode::Operand::PAYLOAD_MASK)), r.get(Register::from_raw(i.c & quench_runtime::bytecode::Operand::PAYLOAD_MASK)))
        } else if const { is_notes_row::<OP, FLAG>() } {
            crate::dispatch_fast::operand_feedback::row_operands(cx, r, i)
        } else {
            (Value::integer(0), Value::integer(0))
        };
        // Number arithmetic notes on its binary64 path itself (`observe_operands`), so its int32 result
        // tests nothing after the step; any other arithmetic row notes the pair its step completed.
        let arithmetic = if const { is_notes_row::<OP, FLAG>() } { operation.is_float_arithmetic() } else { false };
        if const { is_notes_row::<OP, FLAG>() } {
            if arithmetic { frame.feedback = Some((cx, ip)); }
        }
        let step = if const { literal_row(LaneFields::<OP, FLAG>::OPCODE) } { literal_step::<OP, ACC, FLAG>(cx, r, ip, view, operation) }
            else if const { operator_frame_row(LaneFields::<OP, FLAG>::OPCODE) } { operator_frame::<OP, ACC>(cx, r, ip, view, arithmetic).step::<OP>(operation) }
            else if const { is_property_read_row::<OP, FLAG>() } {
                (const { select_property_read_step::<ACC, FLAG>() })(&mut stage, &mut frame, operation, own)
            }
            else { step_row::<OP, _>(&mut stage, &mut frame, operation) };
        if const { is_notes_row::<OP, FLAG>() } {
            if !arithmetic && let Step::Value(value) = step {
                // SAFETY: the record is this arithmetic record of the running view.
                unsafe { crate::dispatch_fast::operand_feedback::note_unless_int32(cx, ip, operands, Value::from_bits(value)) };
            }
        }
        // An element record notes the kind of the value it read or stored, as a typed record's access or a dense one's
        // (`note_element`); a store's value is its `a` register, which its step leaves in place.
        if const { element_row(LaneFields::<OP, FLAG>::OPCODE) } {
            if let Step::Value(value) = step {
                let element = if const { crate::dispatch_fast::typed_site_kind(FLAG).is_some() } { OperandKinds::TYPED } else { OperandKinds::DENSE };
                let moved = if const { quench_runtime::staged::element_read_family(LaneFields::<OP, FLAG>::OPCODE) } { Value::from_bits(value) } else { r.get(Register::from_raw(i.a)) };
                // SAFETY: the record is this element record of the running view.
                unsafe { crate::dispatch_fast::operand_feedback::note_element(cx, ip, element, moved) };
            }
        }
        if const { is_store_row::<OP, FLAG>() } {
            match step {
                Step::Value(_) => store_completed!(OP, FLAG, cx, r, ip, i, view, frame),
                Step::Unresolved => store_miss!(OP, FLAG, r, ip, view),
                Step::Control(LaneControl::Edge(Edge::Leave)) => return exit(cx, LaneExit::At((ip) as usize)),
                Step::Control(LaneControl::Resumed(resumed)) => resume!(cx, resumed),
                Step::Control(_) => {
                    sibling!(const { row_miss::<FLAG>(LaneFields::<OP, FLAG>::OPCODE) }.dispatch(), r, ip, view)
                }
            }
        } else if const { is_property_read_row::<OP, FLAG>() } {
            match step {
                Step::Value(value) => {
                    let value = Value::from_bits(value);
                    let script: *mut LaneContext = view.memory.bytes.cast();
                    if const { crate::dispatch_fast::returning_field_site(FLAG) } {
                        // A returning read's value completes its activation as a returning record does
                        // (`lane_return_value!`), so it writes no register.
                        lane_return_value!(script, ip, value, crate::dispatch_fast::returning_leaf(FLAG))
                    } else if const { crate::dispatch_fast::sink_site(FLAG) } {
                        // A sinking read stores its value to `this` before its register is written: a refused
                        // store repeats the read from the registers as they were.
                        let Some(site) = crate::dispatch_fast::sink_operands(script, i) else {
                            sibling!(crate::dispatch_fast::row_get_field_sink, r, ip, Carried::script_in(script, view))
                        };
                        if quench_runtime::staged::property::PropertyFrame::sink_store(&mut frame, &mut stage, site, value.to_bits()).is_none() {
                            sibling!(crate::dispatch_fast::row_get_field_sink, r, ip, Carried::script_in(script, view))
                        }
                        r.set(quench_runtime::bytecode::Register::from_raw(i.a & quench_runtime::bytecode::REGISTER_MASK), value);
                        next!(script, r, following(ip), Carried::script_in(script, view))
                    } else {
                        r.set(Register::from_raw(i.a), value);
                        if const { crate::dispatch_fast::math_site(FLAG) } {
                            let resume = crate::dispatch_fast::native_calls::math_row_resume::<_, FLAG>(&mut frame, &mut stage, r, ip, value.to_bits());
                            next!(script, r, resume, Carried::script_in(script, view))
                        } else {
                            next!(script, r, following(ip), Carried::script_in(script, view))
                        }
                    }
                }
                Step::Unresolved => property_miss!(),
                Step::Control(LaneControl::Edge(Edge::Leave)) => return exit(cx, LaneExit::At((ip) as usize)),
                Step::Control(LaneControl::Resumed(resumed)) => resume!(cx, resumed),
                Step::Control(_) => {
                    sibling!(const { row_miss::<FLAG>(LaneFields::<OP, FLAG>::OPCODE) }.dispatch(), r, ip, view)
                }
            }
        } else if const { element_row(LaneFields::<OP, FLAG>::OPCODE) } {
            match step {
                Step::Value(value) => {
                    if const { !quench_runtime::staged::row_writes_result(LaneFields::<OP, FLAG>::OPCODE) } {
                        r.set(Register::from_raw(i.a), Value::from_bits(value));
                    }
                    if const { row_produces(LaneFields::<OP, FLAG>::OPCODE) } {
                        next!(cx, r, following(ip), Carried { acc: Slot::of(Value::from_bits(value)), ..view })
                    }
                    next!(cx, r, following(ip), view)
                }
                Step::Unresolved => {
                    let carried = Carried::script_in(cx, view);
                    // Reads keep their result accumulator on the full heap path.
                    if const { FLAG == FLAG_SET } {
                        if const { quench_runtime::staged::element_read_family(LaneFields::<OP, FLAG>::OPCODE) } {
                            sibling!(lane_row!(generated_row; OP, ACC_NONE, FLAG_UNREAD, TYPED).dispatch(), r, ip, carried)
                        } else {
                            sibling!(crate::dispatch_fast::element_protocol_row(false, TYPED).dispatch(), r, ip, carried)
                        }
                    } else if const { quench_runtime::staged::element_read_family(LaneFields::<OP, FLAG>::OPCODE) } {
                        sibling!(get_index_miss_in_lane::<TYPED>, r, ip, carried)
                    } else {
                        sibling!(set_index_miss::<TYPED>, r, ip, carried)
                    }
                }
                Step::Control(LaneControl::Edge(Edge::Leave)) => return exit(cx, LaneExit::At((ip) as usize)),
                Step::Control(LaneControl::Resumed(resumed)) => resume!(cx, resumed),
                Step::Control(_) => {
                    if const { local_result_site(OP, FLAG) } {
                        if let Some((register, _, kept)) = local { r.set(register, kept); }
                    }
                    sibling!(const { row_miss::<FLAG>(LaneFields::<OP, FLAG>::OPCODE) }.dispatch(), r, ip, view)
                }
            }
        } else {
            match step {
                Step::Value(value) => {
                    if const { local_result_site(OP, FLAG) } {
                        let Some((register, slot, kept)) = local else { unreachable!() };
                        // SAFETY: `numeric_local_slot` gave a live local slot of the running frame.
                        unsafe { *slot = Value::from_bits(value) };
                        r.set(register, kept);
                        next!(cx, r, following(ip), view)
                    } else {
                        if const { !quench_runtime::staged::row_writes_result(LaneFields::<OP, FLAG>::OPCODE) } {
                            r.set(Register::from_raw(i.a), Value::from_bits(value));
                        }
                        if const { row_produces(LaneFields::<OP, FLAG>::OPCODE) } {
                            next!(cx, r, following(ip), Carried { acc: Slot::of(Value::from_bits(value)), ..view })
                        }
                        // No record reads a non-producer's accumulator (`derive_lane_view`).
                        next!(cx, r, following(ip), view)
                    }
                }
                // A row that left the lane run ends the run.
                Step::Control(LaneControl::Edge(Edge::Leave)) => return exit(cx, LaneExit::At((ip) as usize)),
                // A transfer (a Wasm return) resumes the register file the frame switched to.
                Step::Control(LaneControl::Resumed(resumed)) => resume!(cx, resumed),
                Step::Control(_) | Step::Unresolved => {
                    if const { local_result_site(OP, FLAG) } {
                        if let Some((register, _, kept)) = local { r.set(register, kept); }
                    }
                    sibling!(const { row_miss::<FLAG>(LaneFields::<OP, FLAG>::OPCODE) }.dispatch(), r, ip, view)
                }
            }
        }
        }
    }
}
