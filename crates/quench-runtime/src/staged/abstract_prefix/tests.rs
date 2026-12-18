use super::*;

const X: Atom = Atom::from_raw(0);
const Y: Atom = Atom::from_raw(1);

#[test]
fn a_read_can_continue_only_after_all_incoming_paths_store_the_field() {
    let start = Prefix::Building(Vec::new());
    let left = start.advance(&Effect::Store(X)).advance(&Effect::Store(Y));
    let right = start.advance(&Effect::Store(Y));
    let both = left.intersect(&right);
    assert_eq!(both.advance(&Effect::Read(X)), Prefix::Observed);
    assert_eq!(both.advance(&Effect::Read(Y)), right);
    assert_eq!(both.advance(&Effect::Store(Y)), right);
}

#[test]
fn no_store_after_observation_adds_a_guarantee() {
    let building = Prefix::Building(vec![X]);
    let observed = building.advance(&Effect::Observes);
    assert_eq!(observed.advance(&Effect::Store(Y)), Prefix::Observed);
    assert_eq!(observed.intersect(&building), building);
    assert_eq!(building.intersect(&observed), building);
    assert_eq!(building.advance(&Effect::Quiet), building);
}
