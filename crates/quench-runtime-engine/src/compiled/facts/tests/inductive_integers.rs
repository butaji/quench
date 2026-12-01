//! Inductive and overflow facts tests: inductive integers.

use super::*;

#[test]
fn inductive_integer_definitions_preserve_unchanged_arms_and_all_latches() {
    for body in [
        "let acc=seed,i=0;while(i<n){i=(i+1)|0;if(flag)acc=(acc+1)|0;}return acc;",
        "let acc=seed,i=0;while(i<n){i=(i+1)|0;if(flag)continue;acc=(acc+1)|0;}return acc;",
        "let acc=seed,i=0;while(i<n){i=(i+1)|0;if(flag)acc=(acc+1)|0;else acc=(acc-1)|0;}return acc;",
    ] {
        let (initial, homes) = infer_inductive(body, &["acc"]);
        assert_eq!(initial[usize::from(homes[0])], Type::INT32, "{body}");
    }
}

#[test]
fn inductive_integer_definitions_reject_wide_and_unproved_writes() {
    for update in [
        "acc=0.5",
        "acc=2147483648",
        "acc='text'",
        "acc=1n",
        "acc=true",
        "acc=seed",
    ] {
        let body = format!(
            "let acc=seed,i=0;while(i<n){{i=(i+1)|0;if(flag)acc=(acc+1)|0;else {update};}}return acc;"
        );
        let (initial, homes) = infer_inductive(&body, &["acc"]);
        assert_eq!(initial[usize::from(homes[0])], Type::ANY, "{update}");
    }
}

#[test]
fn inductive_integer_definitions_remove_failed_dependencies() {
    let body =
        "let x=seed,y=seed,i=0;while(i<n){i=(i+1)|0;if(flag){x=0;y=0;}else{x=y;y=0.5;}}return x;";
    let (initial, homes) = infer_inductive(body, &["x", "y"]);
    assert!(
        homes
            .iter()
            .all(|home| initial[usize::from(*home)] == Type::ANY)
    );
    // A home without its own candidate proof cannot supply an I32 fact.
    let (initial, homes) = infer_inductive(
        "let x=seed,y=seed,i=0;while(i<n){i=(i+1)|0;if(flag)x=0;else x=y;}return x;",
        &["x"],
    );
    assert_eq!(initial[usize::from(homes[0])], Type::ANY);
}
