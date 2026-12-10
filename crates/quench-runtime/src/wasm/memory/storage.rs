//! Linear memory backing stores: the bytes, their reservations and the locked views of them.

use std::ops::Range;

/// One linear memory's backing store. The memory type decides the variant:
/// an unshared memory belongs to one agent, so a borrow flag serializes its
/// accesses; agents sharing a backing store synchronize through its lock.
/// Imports retain the original cell, so both variants have one owner cell.
#[derive(Debug)]
pub enum MemoryStorage {
    Unshared(std::cell::RefCell<LinearBytes>),
    Shared(std::sync::Arc<SharedMemory>),
}

/// A backing store that several agents may access concurrently.
#[derive(Debug)]
pub struct SharedMemory(pub(crate) crate::shared_backing::SharedBacking);

/// A linear memory's bytes. Either an ordinary heap buffer, or a fixed
/// virtual reservation whose accessible prefix grows in place: the bytes
/// never move, and every address a memory32 access can form (an i32 index
/// plus a u32 offset plus the access width) lies inside the reservation, so
/// an access past the accessible prefix faults instead of reaching other
/// memory. Compiled code relies on that fault in place of a bounds check.
#[derive(Debug)]
pub struct LinearBytes {
    repr: LinearRepr,
}

#[derive(Debug)]
enum LinearRepr {
    Heap(Vec<u8>),
    Reserved { base: *mut u8, len: usize },
}

/// The largest memory32: the whole i32 address space, the largest accessible prefix of a
/// reservation.
pub(crate) const MEMORY32_LIMIT: usize = u32::MAX as usize + 1;

/// The page granularity of the reservation's accessible prefix.
pub(crate) const HOST_PAGE: usize = 4096;

/// The reservation a guarded memory32 needs: every index plus offset plus
/// a full SIMD access, rounded up to a host page.
pub(crate) const GUARDED_RESERVATION: usize = MEMORY32_LIMIT * 2 + HOST_PAGE;
const _: () = assert!(crate::wasm::V128_BYTES <= HOST_PAGE);

/// Where a guarded reservation is asked to start: low enough that its base
/// fits a signed 32-bit displacement, so compiled code can address the
/// memory as index plus constant. The kernel places the reservation
/// elsewhere when the range is taken.
const RESERVATION_HINT: usize = 1 << 30;

impl LinearBytes {
    #[quench_macros::test_visible]
    pub(crate) fn heap(bytes: Vec<u8>) -> Self {
        Self {
            repr: LinearRepr::Heap(bytes),
        }
    }

    /// `len` zero bytes in a guarded reservation; `None` when the host
    /// cannot reserve the address space.
    pub(crate) fn reserved(len: usize) -> Option<Self> {
        if len > MEMORY32_LIMIT {
            return None;
        }
        // SAFETY: an inaccessible, unbacked private reservation; checked.
        let base = unsafe {
            libc::mmap(
                RESERVATION_HINT as *mut libc::c_void,
                GUARDED_RESERVATION,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
                -1,
                0,
            )
        };
        if base == libc::MAP_FAILED {
            return None;
        }
        let mut bytes = Self {
            repr: LinearRepr::Reserved {
                base: base.cast(),
                len: 0,
            },
        };
        bytes.grow_to(len).then_some(bytes)
    }

    /// The reservation's base and size when the memory is guarded.
    #[quench_macros::test_visible]
    pub(crate) fn guard(&self) -> Option<(*mut u8, usize)> {
        match self.repr {
            LinearRepr::Reserved { base, .. } => Some((base, GUARDED_RESERVATION)),
            LinearRepr::Heap(_) => None,
        }
    }

    /// Grow to `len` bytes, zero-filling the new suffix; false when the host
    /// refuses the memory.
    pub(crate) fn grow_to(&mut self, new_len: usize) -> bool {
        match &mut self.repr {
            LinearRepr::Heap(bytes) => {
                let extra = new_len.saturating_sub(bytes.len());
                if bytes.try_reserve_exact(extra).is_err() {
                    return false;
                }
                bytes.resize(new_len, 0);
                true
            }
            LinearRepr::Reserved { base, len } => {
                if new_len > MEMORY32_LIMIT {
                    return false;
                }
                let committed = len.next_multiple_of(HOST_PAGE);
                let wanted = new_len.next_multiple_of(HOST_PAGE);
                // SAFETY: a page-aligned range inside the reservation; fresh
                // anonymous pages read as zero.
                if wanted > committed
                    && unsafe {
                        libc::mprotect(
                            base.add(committed).cast(),
                            wanted - committed,
                            libc::PROT_READ | libc::PROT_WRITE,
                        )
                    } != 0
                {
                    return false;
                }
                *len = new_len.max(*len);
                true
            }
        }
    }

    /// Bytes the memory holds for external accounting.
    #[inline]
    pub(crate) fn capacity(&self) -> usize {
        match &self.repr {
            LinearRepr::Heap(bytes) => bytes.capacity(),
            LinearRepr::Reserved { len, .. } => len.next_multiple_of(HOST_PAGE),
        }
    }
}

impl Drop for LinearBytes {
    fn drop(&mut self) {
        if let LinearRepr::Reserved { base, .. } = self.repr {
            // SAFETY: the reservation this value owns.
            unsafe { libc::munmap(base.cast(), GUARDED_RESERVATION) };
        }
    }
}

impl std::ops::Deref for LinearBytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match &self.repr {
            LinearRepr::Heap(bytes) => bytes,
            // SAFETY: the accessible prefix of the reservation.
            LinearRepr::Reserved { base, len, .. } => unsafe {
                std::slice::from_raw_parts(*base, *len)
            },
        }
    }
}

impl std::ops::DerefMut for LinearBytes {
    fn deref_mut(&mut self) -> &mut [u8] {
        match &mut self.repr {
            LinearRepr::Heap(bytes) => bytes,
            // SAFETY: as for `deref`; the memory state owns the bytes.
            LinearRepr::Reserved { base, len, .. } => unsafe {
                std::slice::from_raw_parts_mut(*base, *len)
            },
        }
    }
}

// SAFETY: owned memory like a Vec's buffer; agents share it as `MemoryStorage::direct_view` says.
unsafe impl Send for LinearBytes {}
unsafe impl Sync for LinearBytes {}

pub enum MemoryGuard<'a> {
    Unshared(std::cell::RefMut<'a, LinearBytes>),
    Shared(std::sync::MutexGuard<'a, crate::shared_backing::State>),
}

impl std::ops::Deref for MemoryGuard<'_> {
    type Target = LinearBytes;
    fn deref(&self) -> &LinearBytes {
        match self {
            Self::Unshared(state) => state,
            Self::Shared(state) => &state.bytes,
        }
    }
}
impl std::ops::DerefMut for MemoryGuard<'_> {
    fn deref_mut(&mut self) -> &mut LinearBytes {
        match self {
            Self::Unshared(state) => state,
            Self::Shared(state) => &mut state.bytes,
        }
    }
}

impl MemoryStorage {
    #[quench_macros::test_visible]
    pub(crate) fn new(bytes: LinearBytes, shared: bool) -> Self {
        if shared {
            Self::Shared(std::sync::Arc::new(SharedMemory::new(bytes)))
        } else {
            Self::Unshared(std::cell::RefCell::new(bytes))
        }
    }

    #[inline]
    pub fn lock(&self) -> MemoryGuard<'_> {
        match self {
            // An unshared memory's accessors never nest, as with the shared lock.
            Self::Unshared(state) => MemoryGuard::Unshared(state.borrow_mut()),
            Self::Shared(memory) => memory.lock(),
        }
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Unshared(state) => state.borrow().len(),
            Self::Shared(memory) => memory.len(),
        }
    }

    #[inline]
    pub(crate) fn capacity(&self) -> usize {
        self.lock().capacity()
    }

    pub(crate) fn copy_from(&self, source: &Self, input: Range<usize>, output: Range<usize>) {
        match (self, source) {
            (Self::Shared(destination), Self::Shared(source)) => {
                destination.copy_from(source, input, output)
            }
            _ if std::ptr::eq(self, source) => {
                self.lock().copy_within(input, output.start);
            }
            // At most one side is shared, so only one lock is taken.
            _ => {
                let source = source.lock();
                self.lock()[output].copy_from_slice(&source[input]);
            }
        }
    }
}

impl SharedMemory {
    #[inline]
    pub(crate) fn new(bytes: LinearBytes) -> Self {
        Self(crate::shared_backing::SharedBacking::from_wasm(bytes))
    }

    #[inline]
    pub(crate) fn lock(&self) -> MemoryGuard<'_> {
        MemoryGuard::Shared(self.0.lock())
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        let _order = crate::shared_backing::memory_order();
        self.lock().len()
    }

    #[inline]
    pub(crate) fn copy_from(&self, source: &Self, input: Range<usize>, output: Range<usize>) {
        self.0.copy_from(&source.0, input, output);
    }
}

/// Immutable data segments and locked linear memory share a byte-read view.
pub enum MemoryRead<'a> {
    Buffer(crate::heap::BufferRead<'a>),
    Memory(MemoryGuard<'a>),
}

impl std::ops::Deref for MemoryRead<'_> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Buffer(bytes) => bytes,
            Self::Memory(bytes) => bytes,
        }
    }
}
