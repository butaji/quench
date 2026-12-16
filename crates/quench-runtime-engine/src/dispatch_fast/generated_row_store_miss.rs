// A store's miss: the general write's activation path (`GENERAL_SITE`, `POLY_SITE`), or the
// classifier that names the site the record moves to (`row_set_field_classify`).
macro_rules! store_miss { ($op:ident, $flag:ident, $r:ident, $ip:ident, $view:ident) => {{
            let script: *mut LaneContext = $view.memory.bytes.cast();
            if const { $flag == crate::dispatch_fast::ADD_SITE } {
                // A refused add: the generated general write, which the record keeps from now on.
                requicken(script, $ip, lane_row!(generated_row; $op, ACC_NONE, crate::dispatch_fast::GENERAL_SITE, TYPED), crate::dispatch_fast::rewrite::Why::WIDEN);
                sibling!(general_step_in_lane, $r, $ip, Carried::script_in(script, $view))
            } else if const { $flag == crate::dispatch_fast::GENERAL_SITE || $flag == crate::dispatch_fast::POLY_SITE } {
                sibling!(general_step_in_lane, $r, $ip, Carried::script_in(script, $view))
            } else if const { crate::dispatch_fast::store_formed_site($flag) } {
                // A store instance missed: it retires to the plain row, which stores it, with the VM's stores the
                // instance does not carry (`frame.stores`), and re-chooses the instance from the hint it leaves
                // (`requicken_store_form`); a hint the VM's store moved to a form no instance fixes keeps the plain row.
                requicken(script, $ip, lane_row!(generated_row; $op, ACC_NONE, FLAG_UNREAD, TYPED), crate::dispatch_fast::rewrite::Why::WIDEN);
                sibling!(lane_row!(generated_row; $op, ACC_NONE, FLAG_UNREAD, TYPED).dispatch(), $r, $ip, Carried::script_in(script, $view))
            } else {
                if const { $flag == FLAG_UNREAD } {
                    // A tracked runtime's own hint store is the record's first choice from now on.
                    if let Some(proof) = crate::dispatch_fast::proof::sites::prove_tracked_representations(script) {
                        requicken(script, $ip, lane_row!(generated_row; $op, ACC_NONE, crate::dispatch_fast::TRACKED_SITE, TYPED), crate::dispatch_fast::rewrite::Why::quicken(proof));
                    }
                }
                if const { is_this_store_row::<$op, $flag>() } {
                    sibling!(crate::dispatch_fast::row_set_field_classify::<$op, true, TYPED>, $r, $ip, Carried::script_in(script, $view))
                } else {
                    sibling!(crate::dispatch_fast::row_set_field_classify::<$op, false, TYPED>, $r, $ip, Carried::script_in(script, $view))
                }
            }
        }} }
