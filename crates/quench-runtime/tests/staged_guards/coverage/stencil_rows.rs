//! Staged coverage tests: stencil rows.

use super::*;

#[test]
fn stencil_rows_reach_their_step_through_own_helpers_only_when_every_route_is_staged() {
    let code = "fn helper() { step_of::<1, _, _>(a, b, c) }\n\
        fn row() { helper() }\n\
        fn hand() { word_at(1) }\n\
        fn mixed() { match k { 0 => row(), _ => hand() } }\n\
        fn routed() { match k { 0 => row(), _ => helper() } }\n";
    assert_eq!(
        stencil_functions_staged(code, &Default::default()),
        [true, true, false, false, true]
    );
}
