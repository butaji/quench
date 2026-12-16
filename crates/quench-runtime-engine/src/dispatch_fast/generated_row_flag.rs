// Unread boolean-flag row (`FLAG_ROLE && FLAG == FLAG_UNREAD`): proves and quickens once.

macro_rules! define_flag_unread_row {
    ($name:ident) => {
        view_handler! {
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn $name<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(cx, r, ip, i, view) {
                let cx: *mut LaneContext = row_context::<OP>(cx);
                let (flagged, proof) = crate::dispatch_fast::proof::sites::prove_flag_row(
                    i.imm(),
                    lane_row!(generated_row; OP, ACC, FLAG_SET, TYPED),
                    lane_row!(generated_row; OP, ACC, FLAG_CLEAR, TYPED),
                );
                requicken(cx, ip, flagged, crate::dispatch_fast::rewrite::Why::quicken(proof));
                sibling!(flagged.dispatch(), r, ip, view)
            }
        }
    };
}
