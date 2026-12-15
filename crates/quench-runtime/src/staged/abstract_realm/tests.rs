use super::*;

#[test]
fn prototype_sites_do_not_prove_presence() {
    let mut stage = Abstract::default();
    let root = stage.closure_prototype(0);
    let optional = root.join(&mut stage, undefined());
    assert_eq!(stage.sites(root.value), stage.sites(optional.value));
    assert!(stage.prototype_held(root, |_, _| false));
    assert!(!stage.prototype_held(optional, |_, _| false));
    let other = stage.closure_prototype(1);
    let mixed = root.join(&mut stage, other);
    assert!(!stage.prototype_held(mixed, |_, _| false));
    stage.define(root, 1, mixed);
    assert!(!stage.prototype_held(root, |_, _| false));
}

#[test]
fn shared_prototypes_fold_until_a_field_closes_a_cycle() {
    let mut stage = Abstract::default();
    let [root, left, right, child] = [0, 1, 2, 3].map(|site| stage.closure_prototype(site));
    stage.define(root, 1, left);
    stage.define(root, 2, right);
    stage.define(left, 1, child);
    stage.define(right, 1, child);
    assert!(stage.prototype_held(root, |_, _| false));
    stage.define(child, 1, left);
    assert!(!stage.prototype_held(root, |_, _| false));
    assert!(!stage.prototype_held(left, |_, _| false));
}

#[test]
fn prototype_proof_follows_deep_chains_and_checks_the_leaf() {
    let mut stage = Abstract::default();
    let root = stage.closure_prototype(0);
    let mut tail = root;
    for site in 1..4096 {
        let next = stage.closure_prototype(site);
        stage.define(tail, 1, next);
        tail = next;
    }
    stage.define(tail, 1, undefined());
    assert!(stage.prototype_held(root, |_, field| field == undefined()));
    assert!(!stage.prototype_held(root, |_, _| false));
    stage.define(tail, 2, tail);
    assert!(!stage.prototype_held(root, |_, field| field == undefined()));
}
