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
/// name resolution, while slot reads only need `parent`, `function` and `slots`. An owned
/// scope lives in the heap's `environment_scopes` slab; a shared one is named by its program.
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
    /// The scope of an activation of `program` that names nothing else.
    pub(crate) fn program_only(program: Option<u32>) -> Self {
        Self {
            program,
            root_eval_scope: false,
            binding_site_pc: None,
            dynamic_bindings: EnvironmentBindings::Owned(Vec::new()),
            with_objects: Box::default(),
        }
    }

    /// Whether this scope names its program and nothing else, as a function activation's does.
    /// Such a scope is shared: it is the same for every activation of its program.
    #[inline]
    pub(crate) fn is_program_only(&self) -> bool {
        !self.root_eval_scope
            && self.binding_site_pc.is_none()
            && matches!(&self.dynamic_bindings, EnvironmentBindings::Owned(bindings) if bindings.is_empty())
            && self.with_objects.is_empty()
    }
}

/// The tag word of an owned scope: its `id` names a slot of the heap's `environment_scopes`.
/// Any other tag is a shared scope, the tag holding its program plus one (zero for none).
pub const OWNED_SCOPE_TAG: u32 = u32::MAX;

/// An environment's scope as two words, both `u32`: a tag and an id. Shared scopes name a
/// program's scope table: the tag is the program and the id the index of the scope in it,
/// where index zero is the activation scope that names only the program. An owned scope's
/// id is its slot in the heap's scope slab. `Copy`: a record holds the handle, not the scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvironmentScopeRef {
    tag: u32,
    id: u32,
}

/// The decoded form of an `EnvironmentScopeRef`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodedScope {
    Shared { program: Option<u32>, index: u32 },
    Owned(u32),
}

pub(super) static NO_DYNAMIC_BINDINGS: EnvironmentBindings = EnvironmentBindings::Owned(Vec::new());

impl EnvironmentScopeRef {
    /// The shared scope of program `program` at index zero: an activation's, naming only it.
    #[inline]
    pub fn shared(program: Option<u32>) -> Self {
        let tag = program.map_or(0, |program| {
            debug_assert!(program < OWNED_SCOPE_TAG - 1, "programs fit the shared tag");
            program + 1
        });
        Self { tag, id: 0 }
    }

    /// The shared scope of an activation of `program`, which names only the program.
    #[inline]
    pub fn of_program(program: u32) -> Self {
        Self::shared(Some(program))
    }

    /// The two words of the handle, as a snapshot writes them.
    #[inline]
    pub(crate) fn words(self) -> (u32, u32) {
        (self.tag, self.id)
    }

    /// The handle of two words `words` wrote. A restore trusts the snapshot's scope slab to hold
    /// the owned id it names; no check is made here.
    #[inline]
    pub(crate) fn from_words(tag: u32, id: u32) -> Self {
        Self { tag, id }
    }

    /// The owned scope in slot `id` of the heap's scope slab.
    #[inline]
    pub(crate) fn owned(id: u32) -> Self {
        Self {
            tag: OWNED_SCOPE_TAG,
            id,
        }
    }

    /// The scope's two words decoded.
    #[inline]
    pub fn decode(self) -> DecodedScope {
        if self.tag == OWNED_SCOPE_TAG {
            DecodedScope::Owned(self.id)
        } else {
            DecodedScope::Shared {
                program: self.tag.checked_sub(1),
                index: self.id,
            }
        }
    }

    /// The scope slab slot an owned scope names; `None` for a shared one.
    #[inline]
    pub(crate) fn owned_id(self) -> Option<u32> {
        match self.decode() {
            DecodedScope::Owned(id) => Some(id),
            DecodedScope::Shared { .. } => None,
        }
    }

    /// The program a shared scope names; `None` for an owned one or for no program.
    #[inline]
    pub(crate) fn shared_program(self) -> Option<u32> {
        match self.decode() {
            DecodedScope::Shared { program, .. } => program,
            DecodedScope::Owned(_) => None,
        }
    }
}

/// The scope an environment names, read through the heap (`Heap::scope_view`): the fields of
/// an `EnvironmentScope`, whether it is owned or shared.
#[derive(Clone, Copy)]
pub struct ScopeView<'a> {
    program: Option<u32>,
    root_eval_scope: bool,
    binding_site_pc: Option<u32>,
    dynamic_bindings: &'a EnvironmentBindings,
    with_objects: &'a [Value],
}

impl<'a> ScopeView<'a> {
    /// The view of a shared scope of `program`: nothing but the program.
    pub(crate) fn shared(program: Option<u32>) -> Self {
        Self {
            program,
            root_eval_scope: false,
            binding_site_pc: None,
            dynamic_bindings: &NO_DYNAMIC_BINDINGS,
            with_objects: &[],
        }
    }

    /// The view of an owned scope.
    pub(crate) fn of(scope: &'a EnvironmentScope) -> Self {
        Self {
            program: scope.program,
            root_eval_scope: scope.root_eval_scope,
            binding_site_pc: scope.binding_site_pc,
            dynamic_bindings: &scope.dynamic_bindings,
            with_objects: &scope.with_objects,
        }
    }

    #[inline]
    pub fn program(&self) -> Option<u32> {
        self.program
    }

    #[inline]
    pub(crate) fn root_eval_scope(&self) -> bool {
        self.root_eval_scope
    }

    #[inline]
    pub(crate) fn binding_site_pc(&self) -> Option<u32> {
        self.binding_site_pc
    }

    #[inline]
    pub(crate) fn dynamic_bindings(&self) -> &'a EnvironmentBindings {
        self.dynamic_bindings
    }

    #[inline]
    pub(crate) fn with_objects(&self) -> &'a [Value] {
        self.with_objects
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
