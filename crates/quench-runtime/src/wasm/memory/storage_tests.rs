use super::SharedMemory as MemoryStorage;
use std::sync::{Arc, Barrier};

#[test]
fn shared_backing_preserves_mutations_and_orders_opposing_copy_locks() {
    let first = Arc::new(MemoryStorage::new(super::LinearBytes::heap(vec![1; 32])));
    let second = Arc::new(MemoryStorage::new(super::LinearBytes::heap(vec![2; 32])));
    let start = Arc::new(Barrier::new(2));
    std::thread::scope(|scope| {
        for (destination, source) in [(&first, &second), (&second, &first)] {
            let start = start.clone();
            scope.spawn(move || {
                start.wait();
                for _ in 0..100 {
                    destination.copy_from(source, 0..32, 0..32);
                }
            });
        }
    });
    assert_eq!(&**first.lock(), &**second.lock());
    let backing = first.clone();
    std::thread::spawn(move || {
        let mut bytes = backing.lock();
        assert!(bytes.grow_to(64));
        bytes[48] = 7;
    })
    .join()
    .unwrap();
    assert_eq!(first.len(), 64);
    assert_eq!(first.lock()[48], 7);
    first.copy_from(&first, 48..49, 49..50);
    assert_eq!(first.lock()[49], 7);
}
