use super::*;

#[test]
fn sweep_hands_old_slots_to_gc_and_rebases_active_frames() {
    let mut records = RegionRecords::default();
    let caller = records.mark();
    records.slots.push(1);
    let callee = records.mark();
    records.slots.push(2);
    records.transfer_to_collector();
    records.slots.push(3);
    let nested = records.mark();
    records.slots.push(4);
    assert!(records.retire(nested).eq([4]));
    assert!(records.retire(callee).eq([3]));
    records.slots.push(5);
    assert!(records.retire(caller).eq([5]));
}

#[test]
fn caller_cannot_release_a_suspended_frames_slots() {
    let mut records = RegionRecords::default();
    let caller = records.mark();
    records.slots.push(1);
    let saved = records.mark();
    records.slots.push(2);
    records.suspend(saved);
    assert!(records.retire(caller).eq([1]));
}
