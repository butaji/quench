use super::validate_modifier_groups;

#[test]
fn classes_hold_atoms_not_modifier_groups() {
    for pattern in [r"^[(?-i)y]$", r"[a(?-i)]", r"[\](?-i)]", r"(?i:a)[(?-m)]"] {
        assert!(
            validate_modifier_groups(pattern, false).is_ok(),
            "{pattern}"
        );
    }
    assert!(validate_modifier_groups(r"[[a]](?-i)", true).is_err());
    assert!(validate_modifier_groups(r"[a](?-i)", false).is_err());
    assert!(validate_modifier_groups(r"(?ii:a)", false).is_err());
}
