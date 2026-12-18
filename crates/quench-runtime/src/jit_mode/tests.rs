use super::*;

#[test]
fn each_flag_selects_its_cap() {
    let base = |flag| from_flag(flag).map(|cap| allows(cap, Tier::Base));
    assert_eq!(base("--no-jit"), Some(false));
    assert_eq!(base("--b-jit"), Some(!cfg!(target_arch = "aarch64")));
    assert_eq!(base("--u-jit"), Some(!cfg!(target_arch = "aarch64")));
    assert_eq!(base("--q-jit"), None);
    assert_eq!(base("--jit"), None);
    assert_eq!(mode_named("default"), Some(DepthCap::DEFAULT));
    assert_eq!(mode_named("jit"), None);
    let mut chosen = None;
    let error = select(&mut chosen, "--zz-jit").unwrap_err();
    assert!(error.starts_with("unknown JIT flag --zz-jit") && chosen.is_none());
    assert_eq!(DepthCap::default(), DepthCap::DEFAULT);
}
