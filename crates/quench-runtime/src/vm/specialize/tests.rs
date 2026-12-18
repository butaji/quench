use crate::typed_ir::BindingTime;
use crate::typed_ir::Division;

#[test]
fn stable_facts_fold_unless_offline_and_sites_fold_only_online() {
    assert!(Division::Online.folds(BindingTime::Stable));
    assert!(
        Division::Frozen.folds(BindingTime::Stable),
        "a frozen image folds whole-program Stable facts"
    );
    assert!(
        !Division::Offline.folds(BindingTime::Stable),
        "an unfrozen AOT image takes no dependency on heap state"
    );
    assert!(
        !Division::Frozen.folds(BindingTime::Site),
        "a frozen image has no feedback sites"
    );
    assert!(Division::Online.folds(BindingTime::Site));
}
