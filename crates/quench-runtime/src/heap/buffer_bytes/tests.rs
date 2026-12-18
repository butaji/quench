use super::BufferBytes;
#[test]
fn observed_backing_addresses_survive_snapshots_and_independent_writes() {
    let mut original = BufferBytes::from(vec![0; 4096]);
    let address = original.pin_address();
    let mut snapshot = original.clone();
    original.make_mut()[0] = 42;
    snapshot.make_mut()[1] = 17;
    assert_eq!(original.as_ptr_bytes() as usize, address);
    assert_eq!(original.read()[0], 42);
    assert_eq!(original.read()[1], 0);
    assert_eq!(snapshot.read()[0], 0);
    assert_eq!(snapshot.read()[1], 17);
    assert_eq!(original.pin_address(), address);
}
