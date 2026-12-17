// One header for the arena, in-place windows and the stencil layout.
use core::mem::{offset_of, size_of};

/// The first word is a disjoint sum. A dense run publishes its slot count
/// directly. A sparse listing exposes zero slots to every indexed row.
#[repr(C, align(8))]
#[derive(Clone, Copy, Debug)]
pub(crate) struct EnvironmentRunHeaderWords {
    dense_len: u32,
    /// Zero for dense storage, otherwise the listing size plus one.
    /// The empty listing represents absent storage.
    listing: u32,
    /// The collection epoch the link was made in, plus one; zero for no link.
    pub(crate) epoch: u64,
    /// The parent environment's record id, as the link recorded it.
    pub(crate) parent: u32,
    /// The parent environment's run, which a capture walk hops to in the same collection.
    pub(crate) parent_run: u32,
}

impl EnvironmentRunHeaderWords {
    pub(crate) const fn dense(dense_len: u32) -> Self {
        Self { dense_len, listing: 0, epoch: 0, parent: 0, parent_run: 0 }
    }

    pub(crate) const fn sparse(words: u32) -> Self {
        Self { listing: words.checked_add(1).expect("environment listing fits"), ..Self::dense(0) }
    }

    pub(crate) fn dense_len(&self) -> Option<u32> {
        (self.listing == 0).then_some(self.dense_len)
    }

    pub(crate) fn words(&self) -> u32 {
        self.dense_len().unwrap_or_else(|| self.listing - 1)
    }
}

/// The bytes a run's header takes, ahead of its slots.
pub(crate) const ENVIRONMENT_RUN_HEADER_BYTES: usize = size_of::<EnvironmentRunHeaderWords>();
/// Byte offsets of the header's fields from the run's first word.
pub(crate) const ENVIRONMENT_RUN_LEN_OFFSET: usize = offset_of!(EnvironmentRunHeaderWords, dense_len);
pub(crate) const ENVIRONMENT_RUN_LISTING_OFFSET: usize = offset_of!(EnvironmentRunHeaderWords, listing);
