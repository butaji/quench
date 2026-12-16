//! Constructing a backing: from values, from parts, from a generator, or as a young run.

use super::*;

impl ArrayElements {
    /// No values, in the shared empty run.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn new() -> Self {
        Self { run: EMPTY_RUN }
    }

    /// No values, in the shared empty 1-based run.
    #[inline]
    pub(crate) fn new_one_based() -> Self {
        Self {
            run: EMPTY_ONE_BASED_RUN,
        }
    }

    /// A run of one owner with room for `capacity` values, the first `len` uninitialized.
    pub(super) fn allocate(arena: &mut ElementArena, capacity: usize, len: usize) -> Self {
        debug_assert!(capacity > 0 && len <= capacity);
        let kind = ElementKind {
            encoding: Encoding::Wide,
            origin: Origin::Zero,
        };
        let run = arena.alloc(kind, capacity as u32);
        arena.header_mut(run).len = len as u32;
        Self { run }
    }

    pub(crate) fn holes_one_based(arena: &mut ElementArena, len: usize) -> Self {
        Self::from_fn_one_based(arena, len, |_| Value::DELETED)
    }

    pub(crate) fn from_fn_one_based(
        arena: &mut ElementArena,
        len: usize,
        value: impl FnMut(usize) -> Value,
    ) -> Self {
        if len == 0 {
            return Self::new_one_based();
        }
        let elements = Self::from_fn(arena, len, value);
        arena.header_mut(elements.run).len |= Origin::One.header_bits();
        elements
    }

    #[inline]
    pub(crate) fn from_slice(arena: &mut ElementArena, values: &[Value]) -> Self {
        if values.is_empty() {
            return Self::new();
        }
        Self::copied(arena, values, others(values))
    }

    /// A run of `values`, `others` of which are not int32s.
    #[inline]
    pub(super) fn copied(arena: &mut ElementArena, values: &[Value], others: u32) -> Self {
        let mut elements = Self::allocate(arena, values.len(), values.len());
        let target = elements.wide_ptr_mut(arena);
        // SAFETY: the new run holds `values.len()` slots from its first value.
        unsafe { std::ptr::copy_nonoverlapping(values.as_ptr(), target, values.len()) };
        elements.set_others(arena, others);
        elements
    }

    /// A run of the values of `parts`, in order, copied into one allocation of their total
    /// length, their count of other values taken by `others`'s rule, holes included.
    pub(crate) fn from_parts(arena: &mut ElementArena, parts: &[&[Value]]) -> Self {
        let len = parts_len(parts);
        if len == 0 {
            return Self::new();
        }
        let mut elements = Self::allocate(arena, len, len);
        let target = elements.wide_ptr_mut(arena);
        // SAFETY: the new run holds `len` slots from its first value, and no part aliases it.
        let counted = unsafe { write_parts(target, parts) };
        elements.set_others(arena, counted);
        elements
    }

    /// The `len` values `value` gives for each index in order, written straight into a run
    /// allocated at its final size, with no intermediate buffer.
    pub(crate) fn from_fn(
        arena: &mut ElementArena,
        len: usize,
        value: impl FnMut(usize) -> Value,
    ) -> Self {
        if len == 0 {
            return Self::new();
        }
        let mut elements = Self::allocate(arena, len, len);
        let target = elements.wide_ptr_mut(arena);
        // SAFETY: the new run holds `len` slots and the generator cannot alias it.
        let counted = unsafe { write_generated(target, len, value) };
        elements.set_others(arena, counted);
        elements
    }

    /// A young run of the `len` values `value` gives for each index in order: no owner counts
    /// it, so reads admit it until a write or a survived collection copies it to a run of its
    /// own (`make_mut`, `survive_nursery`).
    pub(crate) fn young(
        arena: &mut ElementArena,
        len: usize,
        value: impl FnMut(usize) -> Value,
    ) -> Self {
        debug_assert!(len > 0);
        let kind = ElementKind {
            encoding: Encoding::Wide,
            origin: Origin::Zero,
        };
        let run = arena.alloc_young(kind, len as u32);
        let elements = Self { run };
        let target = elements.wide_ptr_mut(arena);
        // SAFETY: the new run holds `len` slots and the generator cannot alias it.
        let counted = unsafe { write_generated(target, len, value) };
        let header = arena.header_mut(run);
        header.len = len as u32;
        header.others = counted;
        elements
    }

    /// The young run of the values of `parts`, in order, as `from_parts` gives them.
    pub(crate) fn young_from_parts(arena: &mut ElementArena, parts: &[&[Value]]) -> Self {
        let len = parts_len(parts);
        debug_assert!(len > 0);
        let kind = ElementKind {
            encoding: Encoding::Wide,
            origin: Origin::Zero,
        };
        let run = arena.alloc_young(kind, len as u32);
        let elements = Self { run };
        let target = elements.wide_ptr_mut(arena);
        // SAFETY: the run holds `len` values from its first value, and no part aliases it.
        let counted = unsafe { write_parts(target, parts) };
        let header = arena.header_mut(run);
        header.len = len as u32;
        header.others = counted;
        elements
    }
}

/// Initialize a wide run from a projection of its indices. The returned count
/// is dead for a source that already carries it, such as a narrow run.
///
/// # Safety
/// `target` owns `len` writable slots disjoint from all reads by `value`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn write_generated(
    target: *mut Value,
    len: usize,
    mut value: impl FnMut(usize) -> Value,
) -> u32 {
    // SAFETY: the caller provides unaliased slots, possibly uninitialized.
    let slots = unsafe {
        std::slice::from_raw_parts_mut(target.cast::<std::mem::MaybeUninit<Value>>(), len)
    };
    let mut counted = 0;
    for index in 0..len {
        let written = value(index);
        slots[index].write(written);
        counted += other(written);
    }
    counted
}
