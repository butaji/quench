use super::*;

#[test]
fn operator_candidates_match_every_staged_form() {
    use lane_frame::{FORM_COUNT, OPERANDS_NOTED, test_form_facts};
    macro_rules! operators {
        (; $($op:ident),*) => { [$($op),*] };
    }
    let op = quench_runtime::bytecode::index::BINARY as u64;
    for operator in arithmetic_operators!(@with operators ()) {
        for (index, acc) in OPERATOR_ACCS.into_iter().enumerate() {
            for form in 0..FORM_COUNT as u8 {
                let facts = test_form_facts(form);
                let expected = if acc != ACC_NONE && (facts.proven() || facts.guarded()) {
                    LaneRow::NONE.kind()
                } else {
                    RowKind::of("operator_row", &[op, acc.into(), operator.into(), form.into()])
                };
                for observed in [form, form | OPERANDS_NOTED] {
                    let Some(candidate) = operator_candidate(operator, index, observed) else {
                        panic!("missing slot for {operator}/{acc}/{observed}");
                    };
                    assert_eq!(candidate.kind(), expected);
                }
            }
        }
    }
    assert!(operator_candidate(u32::MAX, 0, 0).is_none());
}
