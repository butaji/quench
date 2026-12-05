//! Selector and platform admission checks for the npm AOT qualification.

use super::*;

#[test]
fn target_selectors_respect_exclusions_and_unrestricted_targets() {
    assert!(target_matches(&Value::Null, "darwin"));
    assert!(target_matches(&json!(["!linux"]), "darwin"));
    assert!(!target_matches(&json!(["any", "!darwin"]), "darwin"));
    assert!(!target_matches(&json!(["linux"]), "darwin"));
    assert!(target_matches(&json!(["linux", "darwin"]), "darwin"));
}

#[test]
fn installed_cross_platform_package_does_not_qualify_on_host() {
    let node = json!({"platform":"darwin","arch":"arm64"});
    assert_eq!(
        package_platform(Some(&json!({"os":["linux"],"cpu":["x64"]})), &node)["compatible"],
        false
    );
    let linux = json!({"platform":"linux","arch":"x64","libc":null});
    assert_eq!(
        package_platform(Some(&json!({"libc":["glibc"]})), &linux)["compatible"],
        false
    );
}
