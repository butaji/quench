//! Per-cache-site tables whose empty entries are zero bits.
//!
//! Every installed program appends one entry per cache site to each table, and most sites
//! of a large bundle never run. Encoding an empty entry as zero bits lets a table grow over
//! fresh zero pages without writing them, so a page becomes resident only once a site on it
//! records a cache.

/// An entry kind a `CacheSiteTable` holds: its value is stored as `Stored`, and its empty value
/// stores as zero words.
pub trait SiteEntry: Copy {
    /// The stored form: plain `u32` words, so every byte is initialized.
    type Stored: StoredWords;
    fn store(self) -> Self::Stored;
    fn load(stored: Self::Stored) -> Self;
}

/// A padding-free run of `u32` words whose all-zero value is valid.
///
/// # Safety
/// The type is `u32` or an array of `u32`: no padding, and every bit pattern valid.
pub(super) unsafe trait StoredWords: Copy {}
// SAFETY: plain words.
unsafe impl StoredWords for u32 {}
// SAFETY: plain words.
unsafe impl<const N: usize> StoredWords for [u32; N] {}

/// An index entry whose empty value is `u32::MAX`, stored complemented.
impl SiteEntry for u32 {
    type Stored = u32;
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn store(self) -> u32 {
        !self
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn load(stored: u32) -> Self {
        !stored
    }
}

/// The granule a table's mapping is sized by: the smallest page size of the supported
/// hosts.
/// A grown table doubles its capacity.
const TABLE_GROWTH_FACTOR: usize = 2;
pub(super) const MAPPING_GRANULE_BYTES: usize = 4096;

#[cfg(unix)]
pub(in crate::vm) mod storage {
    use std::ptr::NonNull;

    /// A private anonymous mapping of `bytes` zero bytes.
    pub(in crate::vm) fn map_zeroed(bytes: usize) -> NonNull<u8> {
        // SAFETY: a fresh anonymous private mapping aliases no existing memory.
        let base =
            unsafe { quench_alloc::map_anonymous(bytes, libc::PROT_READ | libc::PROT_WRITE, 0) };
        assert!(base != libc::MAP_FAILED, "cache site table mapping failed");
        NonNull::new(base.cast()).expect("mmap returned a mapping")
    }

    /// Returns a mapping from `map_zeroed`.
    ///
    /// # Safety
    /// `base` and `bytes` name a live mapping from `map_zeroed` that nothing reads again.
    pub(in crate::vm) unsafe fn unmap(base: NonNull<u8>, bytes: usize) {
        // SAFETY: per the contract.
        unsafe { libc::munmap(base.as_ptr().cast(), bytes) };
    }
}

#[cfg(not(unix))]
pub(in crate::vm) mod storage {
    use std::alloc::{Layout, alloc_zeroed, dealloc};
    use std::ptr::NonNull;

    fn layout(bytes: usize) -> Layout {
        Layout::from_size_align(bytes, super::MAPPING_GRANULE_BYTES)
            .expect("cache site table layout")
    }

    pub(in crate::vm) fn map_zeroed(bytes: usize) -> NonNull<u8> {
        // SAFETY: a nonzero size.
        NonNull::new(unsafe { alloc_zeroed(layout(bytes)) })
            .unwrap_or_else(|| std::alloc::handle_alloc_error(layout(bytes)))
    }

    /// # Safety
    /// `base` and `bytes` name a live allocation from `map_zeroed`.
    pub(in crate::vm) unsafe fn unmap(base: NonNull<u8>, bytes: usize) {
        // SAFETY: per the contract.
        unsafe { dealloc(base.as_ptr(), layout(bytes)) };
    }
}

/// Zeroes the entries in the `bytes` at `start`, writing only the words that are not already
/// zero. A write makes its page resident, while an empty page stays unwritten and reads as
/// zero, so clearing an empty range never makes its pages resident.
///
/// # Safety
/// `start..start + bytes` must be a readable and writable range of whole `u32` words inside a
/// live mapping, with `start` word-aligned.
unsafe fn clear_entries(start: *mut u8, bytes: usize) {
    debug_assert!(start as usize % align_of::<u32>() == 0);
    debug_assert!(bytes % size_of::<u32>() == 0);
    let words = start.cast::<u32>();
    for index in 0..bytes / size_of::<u32>() {
        // SAFETY: per the contract, the word lies in the range.
        unsafe {
            if words.add(index).read() != 0 {
                words.add(index).write(0);
            }
        }
    }
}

/// Releases the whole pages inside the `bytes` at `start` to the kernel, which reads them as
/// empty entries again, and clears the partial pages at either end (`clear_entries`). Returns
/// `false`, writing nothing, when the range holds no whole page or the kernel refuses the
/// release.
///
/// # Safety
/// `start..start + bytes` must be a writable, exclusively owned range inside a live private
/// anonymous mapping. No code may read the range before it is reinitialized, unless zero is
/// its empty value.
#[cfg(target_os = "linux")]
pub(super) unsafe fn release_whole_pages(start: *mut u8, bytes: usize) -> bool {
    let page = page_size();
    let address = start as usize;
    let head = address.next_multiple_of(page) - address;
    // A range inside one page ends below its first whole page: no tail, so nothing to release.
    let tail = ((address + bytes) / page * page).saturating_sub(address);
    if head >= tail {
        return false;
    }
    // SAFETY: whole pages inside the table's own private anonymous mapping, every entry of
    // which lies in the range and empties.
    let released =
        unsafe { libc::madvise(start.add(head).cast(), tail - head, libc::MADV_DONTNEED) };
    if released != 0 {
        return false;
    }
    // SAFETY: the partial pages at either end lie in the range, and their boundaries fall on
    // entry boundaries.
    unsafe {
        clear_entries(start, head);
        clear_entries(start.add(tail), bytes - tail);
    }
    true
}

/// The host's page size, which `madvise` ranges align to.
#[cfg(target_os = "linux")]
fn page_size() -> usize {
    static PAGE: quench_stack::lazy::SharedLazy<quench_stack::lazy::Compute<usize>> =
        quench_stack::lazy::SharedLazy::computed(host_page_size);
    *PAGE.get(())
}

/// The host's page size, queried once.
#[cfg(target_os = "linux")]
fn host_page_size() -> usize {
    // SAFETY: a plain query.
    let bytes = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    usize::try_from(bytes)
        .ok()
        .filter(|bytes| bytes.is_power_of_two())
        .unwrap_or(MAPPING_GRANULE_BYTES)
}

/// One entry per cache site. Entries at and past `len` are zero bits, so growth only
/// moves the length.
pub struct CacheSiteTable<T: SiteEntry> {
    base: std::ptr::NonNull<T::Stored>,
    len: usize,
    /// Entries the mapping holds; zero while there is no mapping.
    capacity: usize,
}

// SAFETY: the table owns its mapping as a `Vec` owns its buffer.
unsafe impl<T: SiteEntry + Send> Send for CacheSiteTable<T> {}

impl<T: SiteEntry> Default for CacheSiteTable<T> {
    fn default() -> Self {
        Self {
            base: std::ptr::NonNull::dangling(),
            len: 0,
            capacity: 0,
        }
    }
}

impl<T: SiteEntry> Drop for CacheSiteTable<T> {
    fn drop(&mut self) {
        self.release();
    }
}

impl<T: SiteEntry> CacheSiteTable<T> {
    const ENTRY_BYTES: usize = size_of::<T::Stored>();

    /// A table of `len` empty entries.
    pub(super) fn with_empty(len: usize) -> Self {
        let mut table = Self::default();
        table.extend_empty(len);
        table
    }

    #[inline]
    pub(super) fn len(&self) -> usize {
        self.len
    }

    /// Mapped bytes, resident or not.
    pub(super) fn capacity_bytes(&self) -> usize {
        self.capacity * Self::ENTRY_BYTES
    }

    /// # Safety
    /// `index < self.len()`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) unsafe fn get_unchecked(&self, index: usize) -> T {
        debug_assert!(index < self.len);
        // SAFETY: an index inside the table reads an initialized entry.
        T::load(unsafe { *self.base.as_ptr().add(index) })
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    /// The entries from `index` on, as a pointer `load_from` reads: a caller that holds it
    /// re-derives it whenever the table grows or is replaced, which may move the mapping.
    pub(super) fn entries_from(&self, index: usize) -> *const T::Stored {
        self.base.as_ptr().wrapping_add(index)
    }

    /// Entry `offset` of `entries` (`entries_from`).
    ///
    /// # Safety
    /// `entries` comes from `entries_from` of a table that has not grown or been replaced
    /// since, and `offset` names one of its entries.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) unsafe fn load_from(entries: *const T::Stored, offset: usize) -> T {
        // SAFETY: per the contract.
        T::load(unsafe { *entries.add(offset) })
    }

    pub fn get(&self, index: usize) -> T {
        assert!(index < self.len, "cache site out of range");
        // SAFETY: checked above.
        unsafe { self.get_unchecked(index) }
    }

    /// # Safety
    /// `index < self.len()`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) unsafe fn set_unchecked(&mut self, index: usize, value: T) {
        debug_assert!(index < self.len);
        // SAFETY: an index inside the table names an entry of the mapping.
        unsafe { *self.base.as_ptr().add(index) = value.store() };
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn set(&mut self, index: usize, value: T) {
        assert!(index < self.len, "cache site out of range");
        // SAFETY: checked above.
        unsafe { self.set_unchecked(index, value) }
    }

    /// Entry `index` as stored, for a fact an entry's encoding leaves room for.
    pub(super) fn stored(&self, index: usize) -> &T::Stored {
        assert!(index < self.len, "cache site out of range");
        // SAFETY: checked above; an index inside the table names an entry of the mapping.
        unsafe { &*self.base.as_ptr().add(index) }
    }
    pub fn stored_mut(&mut self, index: usize) -> &mut T::Stored {
        assert!(index < self.len, "cache site out of range");
        // SAFETY: checked above; an index inside the table names an entry of the mapping.
        unsafe { &mut *self.base.as_ptr().add(index) }
    }

    /// Empties the entries of `range`, a site range a reclaimed program left. The pages
    /// wholly inside it go back to the kernel, which reads them as zero, empty, entries
    /// again and keeps them out of the resident set until a site on them records; only the
    /// partial pages at its ends are written. Writing every entry empty, as a reused range
    /// was emptied, made each page of the range resident, though most sites of a large
    /// bundle never record.
    pub(super) fn empty_range(&mut self, range: std::ops::Range<usize>) {
        assert!(
            range.start <= range.end && range.end <= self.len,
            "cache site range out of range"
        );
        if range.is_empty() {
            return;
        }
        // SAFETY: the range lies inside the table's mapping.
        let start = unsafe {
            self.base
                .as_ptr()
                .cast::<u8>()
                .add(range.start * Self::ENTRY_BYTES)
        };
        let bytes = range.len() * Self::ENTRY_BYTES;
        #[cfg(target_os = "linux")]
        {
            // SAFETY: this subrange lies within the table's private anonymous mapping.
            if unsafe { release_whole_pages(start, bytes) } {
                return;
            }
        }
        // SAFETY: the range lies inside the mapping, whole entries.
        unsafe { clear_entries(start, bytes) };
    }

    #[cfg(test)]
    pub(super) fn push(&mut self, value: T) {
        self.extend_empty(1);
        self.set(self.len - 1, value);
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn iter(&self) -> impl Iterator<Item = T> + '_ {
        (0..self.len).map(|index| self.get(index))
    }

    /// Appends `additional` empty entries.
    pub(super) fn extend_empty(&mut self, additional: usize) {
        let len = self
            .len
            .checked_add(additional)
            .expect("cache site count overflow");
        if len > self.capacity {
            self.grow(len);
        }
        self.len = len;
    }

    /// Empties every entry: the kernel drops the mapping's pages, which read as zero again.
    #[cfg(target_os = "linux")]
    pub(super) fn reset(&mut self) {
        if self.capacity != 0 {
            // SAFETY: the table's own private anonymous mapping, whose every entry empties.
            let result = unsafe {
                libc::madvise(
                    self.base.as_ptr().cast(),
                    self.capacity_bytes(),
                    libc::MADV_DONTNEED,
                )
            };
            assert_eq!(result, 0, "cache site table reset failed");
        }
    }

    /// Empties every entry.
    #[cfg(not(target_os = "linux"))]
    pub(super) fn reset(&mut self) {
        // SAFETY: the first `len` entries lie inside the mapping.
        unsafe {
            self.base
                .as_ptr()
                .cast::<u8>()
                .write_bytes(0, self.len * Self::ENTRY_BYTES)
        };
    }

    /// Drops every entry and the mapping.
    pub(super) fn clear(&mut self) {
        self.release();
        *self = Self::default();
    }

    /// Moves the entries to a mapping of at least `wanted` entries.
    fn grow(&mut self, wanted: usize) {
        let capacity = wanted.max(self.capacity * TABLE_GROWTH_FACTOR);
        let bytes = (capacity * Self::ENTRY_BYTES).next_multiple_of(MAPPING_GRANULE_BYTES);
        let base = match self.capacity {
            0 => storage::map_zeroed(bytes),
            // SAFETY: the table's own mapping, which it leaves for the moved one.
            _ => unsafe { self.moved(bytes) },
        };
        self.base = base.cast();
        self.capacity = bytes / Self::ENTRY_BYTES;
    }

    /// The mapping grown to `bytes` in place or moved by the kernel, its pages kept and
    /// its new tail zero.
    ///
    /// # Safety
    /// The table has a mapping, and adopts the returned one.
    #[cfg(target_os = "linux")]
    unsafe fn moved(&mut self, bytes: usize) -> std::ptr::NonNull<u8> {
        // SAFETY: the table's own anonymous mapping.
        let base = unsafe {
            libc::mremap(
                self.base.as_ptr().cast(),
                self.capacity_bytes(),
                bytes,
                libc::MREMAP_MAYMOVE,
            )
        };
        assert!(base != libc::MAP_FAILED, "cache site table mapping failed");
        std::ptr::NonNull::new(base.cast()).expect("mremap returned a mapping")
    }

    /// A fresh mapping of `bytes` holding the entries, the old one returned.
    ///
    /// # Safety
    /// The table has a mapping, and adopts the returned one.
    #[cfg(not(target_os = "linux"))]
    unsafe fn moved(&mut self, bytes: usize) -> std::ptr::NonNull<u8> {
        let base = storage::map_zeroed(bytes);
        // SAFETY: the old mapping holds `len` entries, and the new one is larger.
        unsafe {
            std::ptr::copy_nonoverlapping(
                self.base.as_ptr().cast::<u8>(),
                base.as_ptr(),
                self.len * Self::ENTRY_BYTES,
            )
        };
        self.release();
        base
    }

    fn release(&mut self) {
        if self.capacity != 0 {
            // SAFETY: a nonzero capacity names this table's own mapping, which it drops.
            unsafe { storage::unmap(self.base.cast(), self.capacity_bytes()) };
            self.capacity = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_entries_read_back_and_growth_keeps_recorded_entries() {
        let mut table = CacheSiteTable::<u32>::with_empty(3);
        assert!(table.iter().all(|entry| entry == u32::MAX));
        table.set(1, 7);
        table.extend_empty(MAPPING_GRANULE_BYTES);
        assert_eq!(table.get(1), 7);
        assert_eq!(table.get(MAPPING_GRANULE_BYTES), u32::MAX);
        table.set(MAPPING_GRANULE_BYTES, 0);
        table.reset();
        assert!(table.iter().all(|entry| entry == u32::MAX));
        table.clear();
        assert_eq!(table.len(), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn emptying_already_empty_entries_leaves_their_pages_unwritten() {
        let page = page_size();
        let entries_per_page = page / size_of::<u32>();
        let mut table = CacheSiteTable::<u32>::with_empty(3 * entries_per_page);
        let half = entries_per_page / 2;
        table.empty_range(half..2 * entries_per_page + half);
        assert!(table.iter().all(|entry| entry == u32::MAX));
        let base = table.base.as_ptr().cast::<u8>();
        for index in 0..3 {
            // SAFETY: the three pages lie inside the table's mapping.
            let address = unsafe { base.add(index * page) };
            assert!(!page_resident(address), "page {index} became resident");
        }
    }

    /// Whether the page at `address` is in memory, per `mincore`.
    #[cfg(target_os = "linux")]
    fn page_resident(address: *const u8) -> bool {
        let mut state = 0u8;
        // SAFETY: one page of the table's mapping, and a one-byte residency vector.
        let result = unsafe { libc::mincore(address.cast_mut().cast(), page_size(), &mut state) };
        assert_eq!(result, 0, "mincore failed");
        state & 1 != 0
    }
}
