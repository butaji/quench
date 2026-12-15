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
    let chain = dependencies.chain_cell(&[subject(&child), subject(&parent)]);
    let set = dependencies.chain_cell(&[subject(&other), subject(&parent)]);
    let held = crate::code_dependencies::new_dependency();
    let dependency: std::rc::Rc<dyn crate::code_dependencies::DependentCode> = held.clone();
    assert!(dependencies.hold_layouts(&[subject(&other)], &dependency));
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
    dependencies.retire_cells();
    assert!(
        !set.holds() && !none.holds() && !held.is_published(),
        "a global event retires every cell"
    );
    let fresh = dependencies.chain_cell(&[subject(&other)]);
    other.retire();
    assert!(
        !fresh.holds(),
        "a subjects cell retires at a change to any of its subjects"
    );
}

#[test]
fn a_retired_cells_word_serves_a_new_cell_under_a_new_id() {
    let (dependencies, [child, ..]) = three();
    let first = dependencies.chain_cell(&[child.subject().unwrap()]);
    child.retire();
    let second = dependencies.chain_cell(&[child.subject().unwrap()]);
    assert!(
        !first.holds() && second.holds(),
        "a reused word holds only for the cell that took it"
    );
}
