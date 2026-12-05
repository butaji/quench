// A store's miss: the general write's activation path (`GENERAL_SITE`, `POLY_SITE`), or the
// classifier that names the site the record moves to (`row_set_field_classify`).
macro_rules! store_miss { () => {{
            let script: *mut LaneContext = view.memory.bytes.cast();
            if const { FLAG == crate::dispatch_fast::ADD_SITE } {
                // A refused add: the generated general write, which the record keeps from now on.
                requicken(ip, generated_row!(OP, ACC_NONE, crate::dispatch_fast::GENERAL_SITE));
            }
            if const { FLAG == crate::dispatch_fast::ADD_SITE || FLAG == crate::dispatch_fast::GENERAL_SITE || FLAG == crate::dispatch_fast::POLY_SITE } {
                if this_store {
                    sibling!(crate::dispatch_fast::row_set_this_field_miss, r, ip, Carried::script_in(script, view))
                }
                sibling!(crate::dispatch_fast::row_set_object_field_miss, r, ip, Carried::script_in(script, view))
            }
            if const { FLAG == FLAG_UNREAD } {
                // A tracked runtime's own hint store is the record's first choice from now on.
                if unsafe { vm(script) }.heap_reads().tracks_slot_representations() {
                    requicken(ip, generated_row!(OP, ACC_NONE, crate::dispatch_fast::TRACKED_SITE));
                }
            }
            // A store instance missed: the plain row stores it, with the VM's stores the instance does not
            // carry (`frame.stores`), and re-chooses the instance from the hint it leaves (`requicken_store_form`).
            if const { crate::dispatch_fast::store_formed_site(FLAG) } {
                sibling!(generated_row!(OP, ACC_NONE, FLAG_UNREAD), r, ip, Carried::script_in(script, view))
            }
            if this_store {
                sibling!(crate::dispatch_fast::row_set_field_classify::<OP, true>, r, ip, Carried::script_in(script, view))
            }
            sibling!(crate::dispatch_fast::row_set_field_classify::<OP, false>, r, ip, Carried::script_in(script, view))
        }} }
