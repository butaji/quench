use quench_edge::LayoutId;
// The store rows of `generated_row`, split from its read rows: a named store's plan (`store_plan!`, which sets the
// frame's plan the row steps with) and the completion of a store's value (`store_completed!`). Like `store_miss!`, each
// takes the row's locals as identifiers, since a macro's own locals resolve where it is defined.

// A named store's plan: the layout store over the record's own-field hint, or the general, polymorphic, cell and
// tracked forms the site was requickened to, and the VM's stores where the row keeps them (`frame.stores`).
macro_rules! store_plan { ($op:ident, $flag:ident, $cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident, $frame:ident) => {{
            let script: *mut LaneContext = $view.memory.bytes.cast();
            let general = if const { crate::dispatch_fast::store_formed_site($flag) } {
                typed_nil_store::<TYPED>($r, $i) && typed_key_store_misses::<TYPED>(script, $r, $i, const { is_this_store_row::<$op, $flag>() }, false)
            } else {
                typed_key_store_misses::<TYPED>(script, $r, $i, const { is_this_store_row::<$op, $flag>() }, const { $flag == crate::dispatch_fast::ADD_SITE })
            };
            if general { sibling!(general_step_in_lane, $r, $ip, Carried::script_in(script, $view)) }
            // The live record table: a direct object receiver proves it reserved, and any other
            // receiver leaves at the row's family test before it is addressed.
            // `this` as the VM's own-field hit resolves it (`fixed_this_in_lane`), so a fixed one stores;
            // a plain own-field store row keeps the record's `this` and no call on its path.
            if const { is_this_store_row::<$op, $flag>() } {
                $frame.this = if const { $flag == FLAG_UNREAD || crate::dispatch_fast::store_formed_site($flag) } { $r.this() }
                    else { unsafe { crate::dispatch_fast::fixed_this_in_lane($cx, $r) }.unwrap_or(Value::DELETED) };
            }
            // The VM's stores complete what a row's plan refuses (`PropertyFrame::field_store_host` and
            // its siblings), at every plain store row.
            // A store instance (`store_formed_site`) carries none: what its plan refuses, the plain row
            // completes (`store_miss!`), so the instance makes no call and keeps its values in registers.
            if const { !crate::dispatch_fast::store_formed_site($flag) } { $frame.stores = Some(FieldStores::of::<TYPED>(script)); }
            $frame.plan = Some(if const { $flag == crate::dispatch_fast::ADD_SITE } {
                RecordPlan::own_add()
            } else if const { $flag == crate::dispatch_fast::GENERAL_SITE } {
                RecordPlan::general_store()
            } else if const { $flag == crate::dispatch_fast::POLY_SITE } {
                let hint = $i.field_hint();
                RecordPlan::own_polymorphic(LayoutId::from_raw(hint.receiver), hint.staged_slot())
            } else if const { $flag == crate::dispatch_fast::CELL_STORE_SITE } {
                let hint = $i.field_hint();
                RecordPlan::cell_store(LayoutId::from_raw(hint.receiver), hint.staged_slot(), std::ptr::from_ref::<Vm>(unsafe { vm(script) }))
            } else if const { $flag == crate::dispatch_fast::TRACKED_SITE || $flag == crate::dispatch_fast::NARROW_SITE } {
                let hint = $i.field_hint();
                RecordPlan::own_hinted(LayoutId::from_raw(hint.receiver), hint.staged_slot(), const { $flag == crate::dispatch_fast::NARROW_SITE })
            } else {
                let hint = $i.field_hint();
                // A store instance's form is its hint layout's own: the requicken that chose the row proved it
                // (`requicken_store_form`), and a hint a store moves retires the row (`store_miss!`, the success arm).
                if const { crate::dispatch_fast::store_formed_site($flag) } {
                    if hint.receiver == quench_runtime::vm::NO_FIELD_RECEIVER {
                        store_miss!($op, $flag, $r, $ip, $view)
                    }
                    unsafe { std::hint::assert_unchecked(quench_runtime::staged::ic::layout_form(LayoutId::from_raw(hint.receiver)) == const { crate::dispatch_fast::own_site_form($flag) }) }
                }
                RecordPlan::own_store(LayoutId::from_raw(hint.receiver), hint.staged_slot())
            });
}} }

// A store's value the step completed: the record takes the form its store left, or the form of its hint's storage.
macro_rules! store_completed { ($op:ident, $flag:ident, $cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident, $frame:ident) => {{
            // The value stored is noted as an element is (`note_element`): the store's feedback byte holds its kinds, which
            // the body that stores it reads (`repr::settle_stored`). A store's value is its `a` register, which it leaves in place.
            unsafe { crate::dispatch_fast::operand_feedback::note_element($cx, $ip, OperandKinds::NONE, $r.get(Register::from_raw($i.a))) };
                let script: *mut LaneContext = $view.memory.bytes.cast();
                // The form the VM's own-field store left for the record (`field_store_host`).
                if let Some(hint) = $frame.stored {
                    // A polymorphic store's hint moves monotonically, as its read's does (`field_hints_and_polymorphic::first_layout_hint`): set once,
                    // so receivers that alternate layouts never republish its fact per store.
                    if const { $flag != crate::dispatch_fast::POLY_SITE } {
                        set_field_hint($cx, $ip, hint);
                    } else if $i.field_hint().receiver == quench_runtime::vm::NO_FIELD_RECEIVER {
                        set_field_hint($cx, $ip, hint);
                    }
                    // A tracked runtime's own store completes through the VM's own-field hit each time from the
                    // plain row (its layout store observes no representation): the record takes the tracked
                    // site's hinted store, as a refused one does (`store_miss!`), and stops asking the site.
                    if const { $flag == FLAG_UNREAD } {
                        if unsafe { vm(script) }.heap_reads().tracks_slot_representations() {
                            requicken($cx, $ip, lane_row!(generated_row; $op, ACC_NONE, crate::dispatch_fast::TRACKED_SITE, TYPED), crate::dispatch_fast::rewrite::Why::WIDEN);
                        }
                    }
                    // A store the VM made into a narrow run moves the site to the narrow row (`NARROW_SITE`);
                    // a narrow site whose object is no longer narrow goes back to the own store.
                    if const { $flag == FLAG_UNREAD || $flag == crate::dispatch_fast::NARROW_SITE } {
                        if !unsafe { vm(script) }.heap_reads().tracks_slot_representations() {
                            let narrow = quench_runtime::tier_surface::layouts::auxiliary(LayoutId::from_raw(hint.receiver)) & quench_runtime::value_vec::STORAGE_FORM == quench_runtime::value_vec::NARROW_FORM;
                            if const { $flag == FLAG_UNREAD } {
                                if let Some(proof) = crate::dispatch_fast::proof::sites::prove_narrow_layout(unsafe { vm($cx) }, hint.receiver) { requicken($cx, $ip, lane_row!(generated_row; $op, ACC_NONE, crate::dispatch_fast::NARROW_SITE, TYPED), crate::dispatch_fast::rewrite::Why::quicken(proof)); }
                            } else if !narrow {
                                requicken($cx, $ip, lane_row!(generated_row; $op, ACC_NONE, FLAG_UNREAD, TYPED), crate::dispatch_fast::rewrite::Why::WIDEN);
                            }
                        }
                    }
                }
                // A plain store's record takes the instance of its hint's storage form (`requicken_store_form`, which
                // leaves a tracked or narrow record to its own site). An instance whose hint a VM store moved retires.
                if const { $flag == FLAG_UNREAD } {
                    let layout = $frame.stored.map_or_else(|| $i.field_hint().receiver, |hint| hint.receiver);
                    // An array's own field the VM stored (a Lua table with named keys): the cell store row
                    // makes it from now on (`CELL_STORE_SITE`), which no in-row store of the plain row proves.
                    // Its hint is the array's layout id (`cell_own_hint`), as the cell read's is.
                    let cell = crate::dispatch_fast::proof::sites::prove_cell_store(script, $r.get(Register::from_raw($i.b)), $i.c, $frame.stored.is_some(), const { is_this_store_row::<$op, $flag>() });
                    if let Some(((layout, slot), proof)) = cell {
                        set_record_hint($cx, $ip, quench_edge::ShapeId::from_raw(layout), slot);
                        requicken($cx, $ip, lane_row!(generated_row; $op, ACC_NONE, crate::dispatch_fast::CELL_STORE_SITE, TYPED), crate::dispatch_fast::rewrite::Why::quicken(proof));
                    } else {
                        crate::dispatch_fast::requicken_store_form::<$op>(script, $ip, LayoutId::from_raw(layout), $frame.stored.is_none());
                    }
                }
                if const { crate::dispatch_fast::store_formed_site($flag) } {
                    if $frame.stored.is_some() {
                        requicken($cx, $ip, lane_row!(generated_row; $op, ACC_NONE, FLAG_UNREAD, TYPED), crate::dispatch_fast::rewrite::Why::WIDEN);
                    }
                }
                next!(script, $r, following($ip), Carried::script_in(script, $view))
}} }
