use super::*;

/// A body pays for the one entry both tiers' bodies cross in the bytecodes whose saved
/// interpretation covers it: a stencil body needs more than a Cranelift body, which saves more
/// per bytecode behind the same entry.
#[test]
fn each_lane_body_tier_has_its_own_amortizing_length() {
    let tiers = TierRows::PROCESS.table();
    if tiers.admits_all {
        return;
    }
    let (base, ultra) = (
        tiers.amortizing_instructions(Tier::Base),
        tiers.amortizing_instructions(Tier::Ultra),
    );
    let priors = &tiers.priors;
    let saves = |share: u64, length: usize| {
        length as u64 * priors.interpreter_ns * (PER_MILLE - share) / PER_MILLE
    };
    assert!(
        saves(priors.base_body_share, base) >= priors.body_entry_ns
            && saves(priors.base_body_share, base - 1) < priors.body_entry_ns,
        "{base}"
    );
    assert!(
        saves(priors.body_share, ultra) >= priors.body_entry_ns
            && saves(priors.body_share, ultra - 1) < priors.body_entry_ns,
        "{ultra}"
    );
    assert!(ultra <= base, "{base} and {ultra}");
    assert_eq!(ultra, tiers.amortizing_instructions(Tier::Quick));
}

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
