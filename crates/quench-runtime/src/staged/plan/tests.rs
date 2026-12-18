use super::*;

const BUDGET: usize = 96;

fn plan(kind: CalleeKind, bound: Option<Bound>) -> DirectPlan {
    DirectPlan {
        kind,
        identity: Identity::Guarded(7),
        sloppy: None,
        registers: 2,
        returned: 1,
        bound,
    }
}

fn resolved(plan: DirectPlan, binding: BindingTime, body: Option<usize>) -> Option<Resolved> {
    Some(Resolved {
        plan,
        binding,
        body,
    })
}

#[test]
fn a_callee_the_frame_resolved_is_guarded_unless_its_identity_folds() {
    let script = plan(CalleeKind::Script, None);
    assert_eq!(plan_entry(None, BUDGET), CallEntry::Helper);
    for binding in [
        BindingTime::Location,
        BindingTime::Site,
        BindingTime::Dynamic,
    ] {
        assert_eq!(
            plan_entry(resolved(script, binding, None), BUDGET),
            CallEntry::Direct(script),
            "{binding:?}"
        );
    }
    let folded = DirectPlan {
        identity: Identity::Folded(7),
        ..script
    };
    for binding in [BindingTime::Static, BindingTime::Stable] {
        assert_eq!(
            plan_entry(resolved(script, binding, None), BUDGET),
            CallEntry::Direct(folded),
            "{binding:?}"
        );
    }
}

#[test]
fn a_stable_script_callee_inlines_within_the_budget_and_nothing_else_does() {
    let script = plan(CalleeKind::Script, None);
    let folded = DirectPlan {
        identity: Identity::Folded(7),
        ..script
    };
    assert_eq!(
        plan_entry(resolved(script, BindingTime::Stable, Some(BUDGET)), BUDGET),
        CallEntry::Inline(folded)
    );
    assert_eq!(
        plan_entry(
            resolved(script, BindingTime::Stable, Some(BUDGET + 1)),
            BUDGET
        ),
        CallEntry::Direct(folded),
        "too large"
    );
    assert_eq!(
        plan_entry(resolved(script, BindingTime::Site, Some(1)), BUDGET),
        CallEntry::Direct(script),
        "not Stable"
    );
}

#[test]
fn a_construction_and_a_native_callee_are_direct() {
    let class = plan(CalleeKind::Class, None);
    assert!(
        matches!(
            plan_entry(resolved(class, BindingTime::Stable, Some(1)), BUDGET),
            CallEntry::Direct(_)
        ),
        "a construction"
    );
    let native = plan(
        CalleeKind::Native(NativeId {
            index: 3,
            beside: false,
        }),
        None,
    );
    assert!(
        matches!(
            plan_entry(resolved(native, BindingTime::Stable, Some(1)), BUDGET),
            CallEntry::Direct(_)
        ),
        "a native has no body"
    );
}

#[test]
fn a_bound_function_unwraps_only_where_its_identity_folds() {
    let bound = Bound {
        this: 9,
        arguments: WordList { start: 1, count: 2 },
    };
    let target = plan(CalleeKind::Script, Some(bound));
    assert_eq!(
        plan_entry(resolved(target, BindingTime::Site, Some(1)), BUDGET),
        CallEntry::Helper,
        "a guarded bound function is the VM's"
    );
    let folded = DirectPlan {
        identity: Identity::Folded(7),
        ..target
    };
    assert_eq!(
        plan_entry(resolved(target, BindingTime::Stable, Some(1)), BUDGET),
        CallEntry::Direct(folded),
        "a Stable bound function takes its target's entry, not an inlined body"
    );
}

#[test]
fn a_word_list_names_its_constants_and_none_past_them() {
    let constants = [10, 20, 30];
    assert_eq!(WordList { start: 1, count: 2 }.words(&constants), [20, 30]);
    assert_eq!(
        WordList { start: 2, count: 2 }.words(&constants),
        [] as [u64; 0]
    );
}
