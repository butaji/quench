use super::*;

/// Three watched prototypes: `parent`, `child` above it, and `other` on no chain of theirs.
fn three() -> (Dependencies, [Watch; 3]) {
    let mut dependencies = Dependencies::default();
    let watches = [
        dependencies.watch(),
        dependencies.watch(),
        dependencies.watch(),
    ];
    (dependencies, watches)
}

/// A dependency held on the layouts of `subjects`.
fn held_on(
    dependencies: &Dependencies,
    subjects: &[u32],
) -> std::rc::Rc<crate::code_dependencies::PublishedCode<()>> {
    let held = crate::code_dependencies::new_dependency();
    let dependency: std::rc::Rc<dyn crate::code_dependencies::DependentCode> = held.clone();
    assert!(dependencies.hold_layouts(subjects, &dependency));
    held
}

#[test]
fn a_hold_retires_at_a_change_on_its_chain_only() {
    let (dependencies, [child, parent, other]) = three();
    let subject = |watch: &Watch| watch.subject().unwrap();
    let chain = held_on(&dependencies, &[subject(&child), subject(&parent)]);
    let parent_only = held_on(&dependencies, &[subject(&parent)]);
    let other_only = held_on(&dependencies, &[subject(&other)]);
    other.retire();
    assert!(
        chain.is_published() && parent_only.is_published(),
        "a prototype on neither chain retires neither"
    );
    assert!(!other_only.is_published());
    child.retire();
    assert!(
        !chain.is_published(),
        "a change to the chain's first prototype retires it"
    );
    assert!(
        parent_only.is_published(),
        "a change below the parent keeps the parent's own chain"
    );
    let chain = held_on(&dependencies, &[subject(&child), subject(&parent)]);
    parent.retire();
    assert!(
        !chain.is_published() && !parent_only.is_published(),
        "a change to the parent retires every chain through it"
    );
}

#[test]
fn a_dying_prototype_and_a_global_event_retire_layout_holds() {
    let (mut dependencies, [child, parent, other]) = three();
    let subject = |watch: &Watch| watch.subject().unwrap();
    let chain = held_on(&dependencies, &[subject(&child), subject(&parent)]);
    let set = held_on(&dependencies, &[subject(&other), subject(&parent)]);
    dependencies.release(subject(&child));
    assert!(
        !chain.is_published(),
        "a dead prototype's chains retire, so no proof names its reused record"
    );
    assert!(set.is_published());
    dependencies.retire_layouts();
    assert!(
        !set.is_published(),
        "a global event retires every layout holder"
    );
    let fresh = held_on(&dependencies, &[subject(&other)]);
    other.retire();
    assert!(
        !fresh.is_published(),
        "a hold retires at a change to any of its subjects"
    );
}

#[test]
fn sparse_fact_readers_share_storage_with_distinct_proof_keys() {
    let count = 4096;
    let mut entries = vec![[std::cell::Cell::new(1), std::cell::Cell::new(0)]; count];
    let store = FactStore::new(NonNull::new(entries.as_mut_ptr()).unwrap(), count as u32);
    let (dependencies, [child, parent, other]) = three();
    let last = (count - 1) as u32;
    let subject = |watch: &Watch| [watch.subject().unwrap()];
    dependencies.prove_fact(store, last, &subject(&child));
    dependencies.prove_fact(store, last, &subject(&child));
    assert_eq!(dependencies.table().readers.len(), 1);
    dependencies.prove_fact(store, 0, &subject(&parent));
    dependencies.prove(ProofKind::IndexFreeChain, &subject(&other), |_| {});
    assert_eq!(dependencies.table().readers.len(), 3);
    other.retire();
    assert_eq!(entries[0][0].get(), 1);
    child.retire();
    assert_eq!(entries[last as usize][0].get(), 0);
    assert_eq!(entries[0][0].get(), 1);
    entries[last as usize][0].set(2);
    dependencies.prove_fact(store, last, &subject(&parent));
    parent.retire();
    assert_eq!(entries[0][0].get(), 0);
    assert_eq!(entries[last as usize][0].get(), 0);
}
