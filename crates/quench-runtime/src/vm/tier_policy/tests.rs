use super::*;


#[test]
fn the_tier_table_is_consistent() {
    let lane = &TierRows::PROCESS.table().lane_body;
    assert!(
        lane.warmup_entries > 0
            && lane.base_entries > 0
            && lane.base_entries <= lane.warmup_entries
    );
    // The reoptimization threshold doubles per recompile and must not overflow its counter.
    assert!(u32::from(lane.reoptimize_exits) << lane.max_recompiles <= u32::from(u16::MAX));
    let looks = TierRows::PROCESS.table().js_function.promotion_looks;
    assert!(
        looks.windows(2).all(|pair| pair[0].0 < pair[1].0),
        "looks grow"
    );
    assert!(
        looks
            .iter()
            .all(|(observations, minimum)| minimum <= observations)
    );
    for policy in crate::MemoryPolicy::ALL {
        let row = by_policy(policy);
        // The loop tier's site analysis belongs to the function tiers.
        assert!(!row.loop_tier || row.js_function_tiers, "{policy:?}");
    }
}
