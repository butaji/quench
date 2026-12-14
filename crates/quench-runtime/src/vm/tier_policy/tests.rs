use super::*;

#[test]
fn the_tier_table_is_consistent() {
    let lane = &TierRows::PROCESS.table().lane_body;
    assert!(lane.base_entries > 0);
    for policy in crate::MemoryPolicy::ALL {
        let row = by_policy(policy);
        // The loop tier's site analysis belongs to the function tiers.
        assert!(!row.loop_tier || row.js_function_tiers, "{policy:?}");
    }
}
