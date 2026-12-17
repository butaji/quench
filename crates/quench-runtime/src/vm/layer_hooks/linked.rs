//! Optional static route tables. Only the installer names the implementation,
//! so images without that installer can omit the routes at link time.
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};

/// The table is complete at link time. Startup publishes just its address.
/// A reader can observe absence or the first published table, never a change
/// of implementation during execution.
pub struct Linked<T: Sync + 'static>(AtomicPtr<T>);

impl<T: Sync + 'static> Linked<T> {
    pub const fn unlinked() -> Self {
        Self(AtomicPtr::new(ptr::null_mut()))
    }

    #[inline]
    pub fn install(&self, table: &'static T) {
        let _ = self.0.compare_exchange(
            ptr::null_mut(),
            ptr::from_ref(table).cast_mut(),
            Ordering::Release,
            Ordering::Relaxed,
        );
    }

    #[inline]
    pub fn get(&self) -> Option<&'static T> {
        let table = self.0.load(Ordering::Acquire);
        // SAFETY: install publishes only shared 'static references to Sync
        // tables. No writer mutates or reclaims the pointee.
        unsafe { table.as_ref() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_keeps_the_first_static_table() {
        static FIRST: [u8; 2] = [1, 2];
        static SECOND: [u8; 2] = [3, 4];
        let linked = Linked::unlinked();
        assert!(linked.get().is_none());
        linked.install(&FIRST);
        linked.install(&SECOND);
        assert!(ptr::eq(linked.get().unwrap(), &FIRST));
    }

    #[test]
    fn concurrent_installers_observe_the_same_table() {
        static TABLES: [usize; 4] = [0, 1, 2, 3];
        let linked = Linked::unlinked();
        let start = std::sync::Barrier::new(TABLES.len());
        std::thread::scope(|scope| {
            for table in &TABLES {
                let (start, linked) = (&start, &linked);
                scope.spawn(move || {
                    start.wait();
                    linked.install(table);
                    let first = linked.get().unwrap();
                    start.wait();
                    assert!(ptr::eq(first, linked.get().unwrap()));
                    assert!(ptr::eq(first, &TABLES[*first]));
                });
            }
        });
    }
}
