//! Lane region element tests: conversions and widths.

use super::*;

#[test]
fn a_float64_sum_loop_has_no_kind_dispatch_in_its_body_and_checks_the_kind_once_before_it() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    // Kinds whose discriminants no other comparison of a sum loop names.
    let kinds = [Kind::Int32, Kind::Float32, Kind::Float64].map(|kind| kind as u64);
    let dispatch = |function: &ir::Function| -> usize {
        let body = loop_body(function);
        kinds
            .iter()
            .map(|&kind| compares_with(function, &body, kind))
            .sum()
    };
    let folded = region_over(SUM, false, false, ElementViews::Typed(Some(Kind::Float64)));
    assert_eq!(
        dispatch(&folded),
        0,
        "a site kind the proof compared is a constant of the loop: {folded}"
    );
    let body = loop_body(&folded);
    let before: Vec<ir::Inst> = folded
        .layout
        .blocks()
        .flat_map(|block| folded.layout.block_insts(block))
        .filter(|inst| !body.contains(inst))
        .collect();
    assert!(
        compares_with(&folded, &before, Kind::Float64 as u64) >= 1,
        "the kind is checked before the loop: {folded}"
    );
    let dynamic = region_over(SUM, false, false, ElementViews::Typed(None));
    assert!(
        dispatch(&dynamic) >= kinds.len(),
        "a view of no site kind dispatches on the record's in the loop: {dynamic}"
    );
}
