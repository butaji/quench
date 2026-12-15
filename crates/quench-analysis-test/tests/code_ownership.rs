//! An analysis-only executable links no code heap. The owner supplies the release operation.
use quench_runtime::vm::engine_types::{Block, CodeMemory};
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn failed_publication_releases_the_grant_once() {
    static RELEASED: AtomicUsize = AtomicUsize::new(0);

    fn publish() -> Result<CodeMemory, ()> {
        let block = Block { region: 2, offset: 64 };
        let _grant = CodeMemory::owned(std::ptr::null_mut(), 128, block, |block, bytes| {
            assert_eq!((block.region, block.offset, bytes), (2, 64, 128));
            RELEASED.fetch_add(1, Ordering::Relaxed);
        });
        Err(())
    }

    assert!(publish().is_err());
    assert_eq!(RELEASED.load(Ordering::Relaxed), 1);
}
