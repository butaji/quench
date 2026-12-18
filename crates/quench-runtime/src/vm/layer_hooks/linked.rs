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
#[path = "linked/tests.rs"]
mod tests;
