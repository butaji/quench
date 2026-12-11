//! A backing's owners: allocation, young runs, release, copy-on-write, and the raw word an array record holds.

use super::*;

impl ArrayElements {
    /// Whether this backing is a young run (`ArrayElements::young`).
    #[inline(always)]
    pub(crate) fn is_young(&self) -> bool {
        self.header().owners == 0 && self.capacity() != 0
    }

    #[inline]
    pub(crate) fn leave_nursery(&mut self) {
        if self.is_young() {
            self.detach();
        }
    }

    /// `leave_nursery` of the backing of an array a collection keeps: a narrow copy where it
    /// has one (`narrowed`), as unwritten young literals mostly stay unwritten.
    #[inline]
    pub(crate) fn survive_nursery(&mut self) {
        if self.is_young() {
            match self.narrowed(Self::layout(self.len()).size()) {
                Some(narrow) => *self = narrow,
                None => self.detach(),
            }
        }
    }

    pub(super) fn layout(capacity: usize) -> Layout {
        Layout::from_size_align(
            VALUES_OFFSET
                + capacity
                    .checked_mul(size_of::<Value>())
                    .expect("array backing overflow"),
            align_of::<Header>(),
        )
        .expect("array backing overflow")
    }

    /// A fresh allocation of `layout` for a backing's header, which the caller writes.
    #[inline]
    pub(super) fn allocate_header(layout: Layout) -> NonNull<Header> {
        // SAFETY: the layout has a non-zero size (the header).
        let pointer = unsafe { alloc(layout) }.cast::<Header>();
        let Some(header) = NonNull::new(pointer) else {
            handle_alloc_error(layout);
        };
        header
    }

    /// A backing of one owner with room for `capacity` values, the first `len` uninitialized.
    pub(super) fn allocate(capacity: usize, len: usize) -> Self {
        debug_assert!(capacity > 0 && len <= capacity);
        let capacity_word = u32::try_from(capacity)
            .ok()
            .filter(|word| word & (BIASED | KEEP_WIDE) == 0)
            .expect("array backing capacity overflow");
        let header = Self::allocate_header(Self::layout(capacity));
        // SAFETY: the allocation is fresh and sized for a header.
        unsafe {
            header.as_ptr().write(Header {
                head: ArrayHeaderHead {
                    owners: 1,
                    len: len as u32,
                    capacity: capacity_word,
                    others: 0,
                },
            });
        }
        Self { header }
    }

    #[inline(always)]
    pub fn capacity(&self) -> usize {
        (self.header().capacity & !(BIASED | KEEP_WIDE)) as usize
    }

    /// The values a front removal dropped ahead of the header (`BIASED`).
    #[inline(always)]
    pub(super) fn bias(&self) -> usize {
        if self.header().capacity & BIASED == 0 {
            return 0;
        }
        // SAFETY: a biased header follows at least one dropped value, whose word holds the bias.
        unsafe { self.header.as_ptr().cast::<usize>().sub(1).read() }
    }

    /// The start and layout of the allocation the header lives in.
    pub(super) fn allocation(&self) -> (*mut u8, Layout) {
        if self.is_narrow() {
            return (
                self.header.as_ptr().cast(),
                Self::narrow_layout(self.capacity()),
            );
        }
        let bias = self.bias();
        // SAFETY: a biased header lies `bias` values into its allocation.
        let start = unsafe { self.header.as_ptr().cast::<Value>().sub(bias) };
        (start.cast(), Self::layout(self.capacity() + bias))
    }

    /// The bytes the values take (capacity times the value width: 4 narrow, 8 wide).
    #[inline]
    pub(crate) fn value_bytes(&self) -> usize {
        self.capacity()
            * if self.is_narrow() {
                size_of::<u32>()
            } else {
                size_of::<Value>()
            }
    }

    /// Requested allocation extent; the shared static empty header owns no allocation.
    #[inline]
    pub(crate) fn allocated_bytes(&self) -> usize {
        match self.capacity() {
            0 => 0,
            _ => self.allocation().1.size(),
        }
    }

    /// Whether this array alone owns its backing, so writes reach no other array.
    #[inline(always)]
    pub(super) fn is_unique(&self) -> bool {
        self.header().owners == 1 && !self.is_encoded()
    }

    /// The backing's identity, which arrays that share it have in common.
    #[inline]
    pub(crate) fn as_ptr(&self) -> *const () {
        self.header.as_ptr().cast()
    }

    /// The owners of this backing; zero for the shared empty one and young runs.
    #[inline]
    pub fn owner_count(&self) -> usize {
        self.header().owners as usize
    }

    /// This array's values for writing: its own backing, copied first when shared or young
    /// (or when it is the shared empty header).
    #[inline(always)]
    pub(crate) fn make_mut(&mut self) -> &mut UniqueElements {
        if !self.is_unique() && self.capacity() != 0 {
            self.detach();
        }
        // SAFETY: `UniqueElements` is a transparent wrapper; the backing is now this array's
        // own, or the empty header, which only growth replaces.
        unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() }
    }

    /// `make_mut` of a backing already this array's own and wide, which copies nothing;
    /// `None`, which changes nothing, where `make_mut` would copy it.
    #[inline(always)]
    pub(crate) fn unique_mut(&mut self) -> Option<&mut UniqueElements> {
        // SAFETY: `UniqueElements` is a transparent wrapper; the backing is this array's own.
        self.is_unique()
            .then(|| unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() })
    }

    #[cold]
    #[inline(never)]
    pub(super) fn detach(&mut self) {
        *self = self.widened();
    }

    /// A wide copy of this backing, of one owner.
    pub(super) fn widened(&self) -> Self {
        let origin = self.header().len & ORIGIN_ONE_LEN;
        if self.is_encoded() {
            // An empty double backing (`double_with_room`) widens to no allocation.
            if self.is_empty() {
                return if origin != 0 {
                    Self::new_one_based()
                } else {
                    Self::new()
                };
            }
            let mut copy = Self::from_fn(self.len(), |index| self.read(index));
            if self.is_narrow() {
                copy.make_mut().set_others(self.header().others);
            }
            // SAFETY: the copy is a fresh allocation of one owner (the length is not zero).
            unsafe {
                let header = copy.header.as_ptr();
                (*header).head.capacity |= KEEP_WIDE;
                (*header).head.len |= origin;
            }
            return copy;
        }
        // SAFETY: the first `len` values of a wide backing are initialized.
        let copy = Self::copied(
            unsafe { std::slice::from_raw_parts(self.values(), self.len()) },
            self.header().others,
        );
        if origin != 0 && copy.capacity() != 0 {
            // SAFETY: fresh allocation owned alone.
            unsafe { (*copy.header.as_ptr()).head.len |= origin };
        }
        copy
    }

    /// The header pointer as a raw word, which takes over this owner (`from_raw`). Its upper
    /// 16 bits are clear, so it is never an object's extras word (`EXTRAS_TAG`).
    #[inline(always)]
    pub(in crate::heap) fn into_raw(self) -> u64 {
        let raw = self.header.as_ptr() as usize as u64;
        std::mem::forget(self);
        assert!(raw >> 48 == 0, "array elements outside 48-bit space");
        raw
    }

    /// The owner `into_raw` gave up.
    ///
    /// # Safety
    /// `raw` came from `into_raw` and no other `ArrayElements` holds that ownership.
    #[inline(always)]
    pub(in crate::heap) unsafe fn from_raw(raw: u64) -> Self {
        // SAFETY: `into_raw` words are header pointers, never null.
        Self {
            header: unsafe { NonNull::new_unchecked(raw as usize as *mut Header) },
        }
    }

    /// The elements a raw word (`into_raw`) owns, borrowed in place.
    ///
    /// # Safety
    /// `raw` holds an `into_raw` word for the borrow's whole lifetime.
    #[inline(always)]
    pub(in crate::heap) unsafe fn from_raw_ref<'a>(raw: *const u64) -> &'a Self {
        // SAFETY: `ArrayElements` is a pointer packed to the alignment of a record's payload word.
        unsafe { &*raw.cast::<Self>() }
    }

    /// `from_raw_ref`, mutably: a replacement written through it is a raw word again.
    ///
    /// # Safety
    /// As `from_raw_ref`.
    #[inline(always)]
    pub(in crate::heap) unsafe fn from_raw_mut<'a>(raw: *mut u64) -> &'a mut Self {
        // SAFETY: as in `from_raw_ref`; the caller holds the word uniquely.
        unsafe { &mut *raw.cast::<Self>() }
    }
}

impl Clone for ArrayElements {
    fn clone(&self) -> Self {
        match (self.header().owners, self.capacity()) {
            (0, 0) => {}
            // A young run has one owner, its array record: a copy owns an allocation.
            (0, _) => return self.widened(),
            (owners, _) => {
                // Only losing unique ownership can falsify a writable proof. A shared
                // backing already admits reads only; another owner changes neither its
                // address nor its bounds.
                if self.is_unique() {
                    super::super::array_proofs::retire_array_storage_proofs();
                }
                let owners = owners
                    .checked_add(1)
                    .expect("array backing owners overflow");
                // SAFETY: arrays are single-threaded; the header is live and only owners write it.
                unsafe { (*self.header.as_ptr()).head.owners = owners };
            }
        }
        Self {
            header: self.header,
        }
    }
}

impl Drop for ArrayElements {
    fn drop(&mut self) {
        // The empty header and young runs count no owner, and no drop frees them.
        let Some(owners) = self.header().owners.checked_sub(1) else {
            return;
        };
        if owners == 0 {
            // SAFETY: the last owner frees the allocation `allocate` made for this capacity;
            // values need no drop.
            let (start, layout) = self.allocation();
            unsafe { release(start, layout) };
        } else {
            // SAFETY: as in `clone`.
            unsafe { (*self.header.as_ptr()).head.owners = owners };
        }
    }
}
