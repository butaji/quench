use super::{ClosureReads, EnvironmentDemand, FunctionReadFacts};
fn function<'a>(
    parent: Option<u32>,
    is_arrow: bool,
    captures: &'a [(u32, u16)],
) -> FunctionReadFacts<'a> {
    FunctionReadFacts {
        parent,
        is_arrow,
        captures,
        named_slots: &[],
        dynamic: false,
        instance_initializer: None,
    }
}

fn slots(demand: EnvironmentDemand<'_>) -> Option<(u32, Vec<u16>, bool)> {
    match demand {
        EnvironmentDemand::Whole => None,
        EnvironmentDemand::Slots {
            owner,
            lexical_this,
            ..
        } => Some((owner, demand.slot_iter().collect(), lexical_this)),
    }
}

#[test]
fn closure_reads_follow_each_closure_and_its_nested_functions() {
    // 0 root { 1 outer(slots 0, 1, 2) { 2 sibling => slot 0; 3 kept() {}; 4 middle() { 5 inner => slot 1 of outer } } }
    let named = [2];
    let mut functions = vec![
        function(None, false, &[]),
        function(Some(0), false, &[]),
        function(Some(1), true, &[(1, 0)]),
        function(Some(1), false, &[]),
        function(Some(1), false, &[]),
        function(Some(4), true, &[(2, 1)]),
    ];
    functions[1].named_slots = &named;
    let reads = ClosureReads::derive(&functions);
    assert_eq!(slots(reads.demand(2, 1)), Some((1, vec![0, 2], true)));
    assert_eq!(slots(reads.demand(3, 1)), Some((1, vec![2], false)));
    assert_eq!(slots(reads.demand(4, 1)), Some((1, vec![1, 2], false)));
    // The inner arrow reads `this` from `middle`, a non-arrow, not from `outer`.
    assert_eq!(slots(reads.demand(5, 2)), Some((1, vec![1, 2], false)));
    assert_eq!(slots(reads.demand(5, 1)), Some((4, vec![], true)));
    // The root's environment holds global bindings, read by name.
    assert!(slots(reads.demand(2, 2)).is_none());
}

#[test]
fn class_constructors_read_what_their_instance_initializers_read() {
    // 0 root { 1 enclosing(slots 0, 1) { 2 constructor; 3 initializer => slot 1 } }
    let mut functions = vec![
        function(None, false, &[]),
        function(Some(0), false, &[]),
        function(Some(1), false, &[]),
        function(Some(1), false, &[(1, 1)]),
    ];
    functions[2].instance_initializer = Some(3);
    let reads = ClosureReads::derive(&functions);
    assert_eq!(slots(reads.demand(2, 1)), Some((1, vec![1], false)));
}

#[test]
fn closures_reading_nothing_take_no_environment() {
    // 0 root { 1 reads nothing; 2 captures root's slot 0 } and 3 nests 4 which reads nothing
    let mut functions = vec![
        function(None, false, &[]),
        function(Some(0), false, &[]),
        function(Some(0), false, &[(1, 0)]),
        function(Some(0), false, &[]),
        function(Some(3), false, &[]),
    ];
    let reads = ClosureReads::derive(&functions);
    assert!(reads.environment_unobservable(1, || false));
    assert!(reads.environment_unobservable(4, || false));
    assert!(!reads.environment_unobservable(2, || false));
    // The root is no closure, and an arrow reading implicit bindings keeps its environment.
    assert!(!reads.environment_unobservable(0, || false));
    functions[1].is_arrow = true;
    let reads = ClosureReads::derive(&functions);
    assert!(!reads.environment_unobservable(1, || true));
    assert!(reads.environment_unobservable(1, || false));
    // A named slot of an ancestor, which a by-name lookup of the chain finds, keeps it.
    let named = [1u16];
    functions[0].named_slots = &named;
    let reads = ClosureReads::derive(&functions);
    assert!(!reads.environment_unobservable(4, || false));
}

#[test]
fn dynamic_scopes_read_their_whole_chain() {
    let mut functions = vec![
        function(None, false, &[]),
        function(Some(0), false, &[]),
        function(Some(1), true, &[(1, 0)]),
    ];
    functions[2].dynamic = true;
    let reads = ClosureReads::derive(&functions);
    assert!(slots(reads.demand(2, 1)).is_none());
    assert!(slots(ClosureReads::default().demand(2, 1)).is_none());
}
