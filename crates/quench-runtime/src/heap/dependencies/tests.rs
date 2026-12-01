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

#[test]
fn a_cell_retires_at_a_change_on_its_chain_only() {
    let (dependencies, [child, parent, other]) = three();
    let subject = |watch: &Watch| watch.subject().unwrap();
    let chain = dependencies.chain_cell(&[subject(&child), subject(&parent)]);
    let parent_only = dependencies.chain_cell(&[subject(&parent)]);
    let other_only = dependencies.chain_cell(&[subject(&other)]);
    assert_eq!(
        dependencies.chain_cell(&[subject(&child), subject(&parent)]),
        chain,
        "one chain shares one cell"
    );
    other.retire();
    assert!(
        chain.holds() && parent_only.holds(),
        "a prototype on neither chain retires neither"
    );
    assert!(!other_only.holds());
    child.retire();
    assert!(
        !chain.holds(),
        "a change to the chain's first prototype retires it"
    );
    assert!(
        parent_only.holds(),
        "a change below the parent keeps the parent's own chain"
    );
    let chain = dependencies.chain_cell(&[subject(&child), subject(&parent)]);
    assert!(
        chain.holds() && chain != parent_only,
        "a retired chain takes a new cell"
    );
    parent.retire();
    assert!(
        !chain.holds() && !parent_only.holds(),
        "a change to the parent retires every chain through it"
    );
}

#[test]
fn a_dying_prototype_and_a_global_event_retire_cells_and_layout_holds() {
    let (mut dependencies, [child, parent, other]) = three();
    let subject = |watch: &Watch| watch.subject().unwrap();
    let chain = dependencies.chain_cell(&[subject(&child), subject(&parent)]);
    let set = dependencies.subjects_cell(&[subject(&other), subject(&parent)]);
    let held = crate::code_dependencies::new_dependency();
    let dependency: std::rc::Rc<dyn crate::code_dependencies::DependentCode> = held.clone();
    assert!(dependencies.hold_layouts(&[subject(&other)], &dependency));
    dependencies.release(subject(&child));
    assert!(
        !chain.holds(),
        "a dead prototype's chains retire, so no proof names its reused record"
    );
    assert!(set.holds() && held.is_published());
    let none = dependencies.chain_cell(&[]);
    assert!(
        none.holds(),
        "the cell of no chain holds until an event no subject names"
    );
    dependencies.retire_cells();
    assert!(
        !set.holds() && !none.holds() && !held.is_published(),
        "a global event retires every cell"
    );
    let fresh = dependencies.subjects_cell(&[subject(&other)]);
    other.retire();
    assert!(
        !fresh.holds(),
        "a subjects cell retires at a change to any of its subjects"
    );
}

#[test]
fn a_retired_cells_word_serves_a_new_cell_under_a_new_id() {
    let (dependencies, [child, ..]) = three();
    let first = dependencies.subjects_cell(&[child.subject().unwrap()]);
    child.retire();
    let second = dependencies.subjects_cell(&[child.subject().unwrap()]);
    assert!(
        !first.holds() && second.holds(),
        "a reused word holds only for the cell that took it"
    );
}
