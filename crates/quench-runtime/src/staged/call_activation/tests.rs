use super::*;

fn admits(activations: u64, limit: u64, free: u64, needed: u64) -> bool {
    concrete_admits_activation([(activations, limit), (free, needed)])
}

#[test]
fn admission_is_the_record_limit_and_the_values_room() {
    assert!(admits(3, 4, 10, 10));
    assert!(
        !admits(4, 4, 10, 10),
        "the limit counts the records, the new one included"
    );
    assert!(!admits(3, 4, 9, 10));
}
