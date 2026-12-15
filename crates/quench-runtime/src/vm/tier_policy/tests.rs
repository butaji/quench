use super::*;

#[test]
fn the_tier_table_is_consistent() {
    for policy in crate::MemoryPolicy::ALL {
        let row = by_policy(policy);
        // The loop tier's site analysis belongs to the function tiers.
        assert!(!row.loop_tier || row.js_function_tiers, "{policy:?}");
    }
}
