//! Environment records: their slots, scope and the bindings a scope keeps.

use super::*;

/// An environment: a function activation's captured bindings (`slots`), its parent's link,
/// its function and its scope. A record of its own family (`Value::direct_environment`).
#[derive(Debug)]
pub struct EnvironmentRecord {
    pub parent: Value,
    pub function: u32,
    pub slots: EnvironmentSlots,
    pub scope: EnvironmentScopeRef,
}

/// An environment's provenance and dynamic-scope state: consulted for eval, `with` and
/// name resolution, while slot reads only need `parent`, `function` and `slots`.
#[derive(Debug, Clone)]
pub struct EnvironmentScope {
    pub program: Option<u32>,
    pub root_eval_scope: bool,
    // A captured lexical scope selects its names from the owning function's
    // binding-site table; slot values remain shared with that activation.
    pub binding_site_pc: Option<u32>,
    pub dynamic_bindings: EnvironmentBindings,
    pub with_objects: Box<[Value]>,
}

impl EnvironmentScope {
    /// Whether this scope names its program and nothing else, as a function activation's does.
    #[inline]
    pub(super) fn is_program_only(&self) -> bool {
        !self.root_eval_scope
            && self.binding_site_pc.is_none()
            && matches!(&self.dynamic_bindings, EnvironmentBindings::Owned(bindings) if bindings.is_empty())
            && self.with_objects.is_empty()
    }
}

/// An environment's `EnvironmentScope` in one word. Most environments are a function's
/// activation, whose scope names only its program: that scope is the word itself, tagged by
/// `INLINE_SCOPE_TAG`, and needs no allocation. Any other scope is a box the word points to.
pub struct EnvironmentScopeRef(std::num::NonZeroUsize);

/// The low bit, never set in a box pointer, marks an inline program-only scope.
pub(super) const INLINE_SCOPE_TAG: usize = 1;

/// An inline scope holds its program plus one (zero for none) above the tag bit.
pub(super) const INLINE_PROGRAM_SHIFT: u32 = INLINE_SCOPE_TAG.trailing_ones();

pub(super) static NO_DYNAMIC_BINDINGS: EnvironmentBindings = EnvironmentBindings::Owned(Vec::new());

impl EnvironmentScopeRef {
    #[inline]
    pub fn new(scope: EnvironmentScope) -> Self {
        if scope.is_program_only()
            && let Some(inline) = Self::inline(scope.program)
        {
            return inline;
        }
        Self::boxed(scope)
    }

    /// The scope of a function's activation, which names only its `program`: `new` of that
    /// scope, without building it first.
    pub fn of_program(program: u32) -> Self {
        Self::inline(Some(program)).unwrap_or_else(|| {
            Self::boxed(EnvironmentScope {
                program: Some(program),
                root_eval_scope: false,
                binding_site_pc: None,
                dynamic_bindings: EnvironmentBindings::Owned(Vec::new()),
                with_objects: Box::default(),
            })
        })
    }

    pub(super) fn inline(program: Option<u32>) -> Option<Self> {
        let payload = program.map_or(Some(0), |program| {
            usize::try_from(program).ok()?.checked_add(1)
        })?;
        (payload.leading_zeros() >= INLINE_PROGRAM_SHIFT).then(|| {
            Self(
                std::num::NonZeroUsize::new(payload << INLINE_PROGRAM_SHIFT | INLINE_SCOPE_TAG)
                    .expect("the tag bit is set"),
            )
        })
    }

    #[inline]
    pub(super) fn boxed(scope: EnvironmentScope) -> Self {
        let pointer = Box::into_raw(Box::new(scope));
        Self(std::num::NonZeroUsize::new(pointer as usize).expect("a box is never null"))
    }

    #[inline(always)]
    pub(super) fn scope(&self) -> Option<&EnvironmentScope> {
        // SAFETY: an untagged word is the pointer `boxed` leaked, owned by `self` until `Drop`.
        (self.0.get() & INLINE_SCOPE_TAG == 0)
            .then(|| unsafe { &*(self.0.get() as *const EnvironmentScope) })
    }

    #[inline(always)]
    pub fn program(&self) -> Option<u32> {
        match self.scope() {
            Some(scope) => scope.program,
            None => (self.0.get() >> INLINE_PROGRAM_SHIFT)
                .checked_sub(1)
                .map(|program| u32::try_from(program).expect("inline programs fit u32")),
        }
    }

    #[inline]
    pub(crate) fn root_eval_scope(&self) -> bool {
        self.scope().is_some_and(|scope| scope.root_eval_scope)
    }

    #[inline]
    pub(crate) fn binding_site_pc(&self) -> Option<u32> {
        self.scope().and_then(|scope| scope.binding_site_pc)
    }

    #[inline]
    pub(crate) fn dynamic_bindings(&self) -> &EnvironmentBindings {
        self.scope()
            .map_or(&NO_DYNAMIC_BINDINGS, |scope| &scope.dynamic_bindings)
    }

    #[inline]
    pub(crate) fn with_objects(&self) -> &[Value] {
        self.scope().map_or(&[], |scope| &scope.with_objects)
    }

    /// The scope, boxed first when it was inline.
    pub(crate) fn make_mut(&mut self) -> &mut EnvironmentScope {
        if self.scope().is_none() {
            *self = Self::boxed(self.to_scope());
        }
        // SAFETY: `self` now holds the box `boxed` leaked, and `&mut self` borrows it uniquely.
        unsafe { &mut *(self.0.get() as *mut EnvironmentScope) }
    }

    #[inline]
    pub(crate) fn to_scope(&self) -> EnvironmentScope {
        self.scope().cloned().unwrap_or_else(|| EnvironmentScope {
            program: self.program(),
            root_eval_scope: false,
            binding_site_pc: None,
            dynamic_bindings: EnvironmentBindings::Owned(Vec::new()),
            with_objects: Box::default(),
        })
    }
}

impl Drop for EnvironmentScopeRef {
    fn drop(&mut self) {
        if self.scope().is_some() {
            // SAFETY: the untagged word is the box `boxed` leaked, dropped exactly once here.
            drop(unsafe { Box::from_raw(self.0.get() as *mut EnvironmentScope) });
        }
    }
}

impl Clone for EnvironmentScopeRef {
    fn clone(&self) -> Self {
        match self.scope() {
            Some(scope) => Self::boxed(scope.clone()),
            None => Self(self.0),
        }
    }
}

impl std::fmt::Debug for EnvironmentScopeRef {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.to_scope().fmt(formatter)
    }
}

#[derive(Clone, Debug)]
/// An environment's slots behind a one-word pointer, which keeps the environment cell within
/// the common cell size.
///
/// Storage is dense, one `EnvironmentSlot` per slot, or sparse for a per-iteration copy of a
/// wide environment (`SPARSE_CLONE_MIN_SLOTS`): `[environment_index(len), shared(owner),
/// (environment_index(slot), slot)...]`. The listed slots are those that differ from sharing
/// with the default owner, sorted by index; every other slot is shared with that owner. The
/// slice header's mark tells the two apart, so a dense read tests one bit it loads anyway.
#[repr(transparent)]
pub struct EnvironmentSlots(
    pub(crate) super::super::thin_slice::ThinBoxSlice<EnvironmentSlot, ENVIRONMENT_PREFIX_WORDS>,
);

/// Words an `EnvironmentSlots::lay_out_in_place` storage takes before its slots.
pub const IN_PLACE_SLOTS_WORDS: usize = super::super::thin_slice::ThinBoxSlice::<
    EnvironmentSlot,
    ENVIRONMENT_PREFIX_WORDS,
>::IN_PLACE_WORDS;

/// Words before an environment's slot storage header (`ThinBoxSlice`'s prefix): the capture
/// link (`EnvironmentSlots::link`). A storage laid out in place has none it may read.
pub(crate) const ENVIRONMENT_PREFIX_WORDS: usize = 2;

/// A per-iteration copy of an environment with at least this many slots stores only the
/// slots it does not share with one owner. A module root with thousands of bindings would
/// otherwise copy every one into each loop iteration's environment a closure keeps; smaller
/// environments stay dense, whose slot reads need no search.
#[quench_macros::test_visible]
pub(crate) const SPARSE_CLONE_MIN_SLOTS: usize = 64;

/// Where a sparse storage's listed pairs start: after its length and default owner.
pub(super) const SPARSE_ENTRIES_START: usize = 2;

/// Words per listed sparse slot: its index, then the slot.
pub(super) const SPARSE_ENTRY_WORDS: usize = 2;

#[derive(Clone, Debug)]
pub enum EnvironmentBindings {
    Owned(Vec<(Atom, Value)>),
    Shared(Value),
}

impl From<Vec<(Atom, Value)>> for EnvironmentBindings {
    fn from(bindings: Vec<(Atom, Value)>) -> Self {
        Self::Owned(bindings)
    }
}
