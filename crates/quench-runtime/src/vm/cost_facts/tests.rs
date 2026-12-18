use super::*;

#[test]
fn every_price_input_invalidates_the_cached_quote() {
    let initial = prices();
    note_epoch(Bytes::measured(100));
    assert_eq!(prices().lambda, IrPerByte::measured(0));
    note_executed(Ir::measured(125));
    assert_eq!(prices().lambda, IrPerByte::measured(1250));
    note_startup();
    assert_ne!(prices().mu_milli, initial.mu_milli);
    note_specialization();
    assert_eq!(prices().p_permille, [0; DependencyClass::COUNT]);
    count_invalidation(DependencyClass::Shape);
    assert_eq!(
        prices().p_permille[DependencyClass::Shape as usize],
        PER_MILLE
    );
    note_specialization();
    assert_eq!(
        prices().p_permille[DependencyClass::Shape as usize],
        PER_MILLE / 2
    );
    assert_eq!(
        prices(),
        TOTALS.with(|state| quote_for(&state.borrow().totals))
    );
}
