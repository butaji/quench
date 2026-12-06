//! Memo leaves: the memoized read leaves and the memo kinds they carry.

use super::*;

/// The memo shapes `script_call_memo_miss` takes as its parameter: a leaf's step
/// (`MemoLeaf::shape`), with `MEMO_FORWARD` set for a leaf a forwarding body reaches
/// (`MemoRead::Forward`), so a site's handler makes its memo's steps with no dispatch on them.
pub(super) const MEMO_FIELD: u8 = 0;

pub(super) const MEMO_ELEMENT: u8 = 1;

pub(super) const MEMO_LENGTH: u8 = 2;

pub(super) const MEMO_NESTED: u8 = 3;

pub(super) const MEMO_FORWARD: u8 = 4;

#[quench_macros::ext(MemoLeafOps1)]
impl MemoLeaf {
    /// Its step's memo shape.
    fn shape(&self) -> u8 {
        match self {
            Self::Field { .. } => MEMO_FIELD,
            Self::Element { .. } => MEMO_ELEMENT,
            Self::Length { .. } => MEMO_LENGTH,
            Self::Nested { .. } => MEMO_NESTED,
        }
    }

    /// The memo form of `read`, whose hits the active program's caches just answered; `None`
    /// for a polymorphic or inherited read.
    fn of(vm: &Vm, code: &ResidualProgram, read: LeafRead) -> Option<Self> {
        let entry = |hit: FieldHit| match hit {
            FieldHit::Own(cache) | FieldHit::Holder(cache) => vm.field_cache_entry(cache),
        };
        Some(match read {
            LeafRead::Field {
                base,
                kind: RETURNING_FIELD_OWN | RETURNING_FIELD_HOLDER,
                cache,
            } => Self::Field {
                base,
                field: vm.field_cache_entry(cache),
            },
            LeafRead::Field { .. } => return None,
            // The memo holds for its callee alone, whose environment fixes the home, so the
            // site's shape and slot under it are a plain own field step.
            LeafRead::Private {
                base,
                site,
                environment,
                ..
            } => Self::Field {
                base,
                field: vm.site_private_field_entry(site, environment)?,
            },
            LeafRead::Element { base, field, index } => Self::Element {
                base,
                field: entry(field),
                index,
            },
            LeafRead::Nested { site } => nested_memo_of(vm, code, site),
        })
    }

    /// This memo with its steps as `Vm::formed_entry` makes them of the objects a call passing
    /// `arguments` on `this` reads, which its steps just answered: each step then proves its
    /// shapes and storage forms by whole-word compares (`Vm::record_field_formed_hit`).
    fn formed(self, vm: &Vm, arguments: ReadArguments, this: Value) -> Self {
        let base_of = |base: u16| {
            read_base_in_lane(quench_runtime::bytecode::FieldBase(base), arguments, this)
        };
        let formed = |field: quench_runtime::vm::FieldCache, base: u16| {
            base_of(base).map_or(field, |object| vm.formed_entry(field, object))
        };
        match self {
            Self::Field { base, field } => Self::Field {
                base,
                field: formed(field, base),
            },
            Self::Element { base, field, index } => Self::Element {
                base,
                field: formed(field, base),
                index,
            },
            Self::Length { base, field } => Self::Length {
                base,
                field: formed(field, base),
            },
            Self::Nested {
                base,
                field,
                second,
            } => {
                let object =
                    base_of(base).and_then(|object| vm.record_field_entry_hit(field, object));
                let second = object.map_or(second, |object| vm.formed_entry(second, object));
                Self::Nested {
                    base,
                    field: formed(field, base),
                    second,
                }
            }
        }
    }

    /// `LeafRead::run` of the read this memo records, of the step `shape` names (a constant
    /// where it inlines); `None` for a memo of another step.
    #[inline(always)]
    fn run(
        &self,
        shape: u8,
        vm: &Vm,
        arguments: ReadArguments,
        this: Value,
        this_record: Option<&quench_runtime::tier_surface::Object>,
    ) -> Option<Value> {
        match *self {
            Self::Field {
                base: field_base,
                field,
            } if shape == MEMO_FIELD => {
                memo_first_step(vm, field, field_base, arguments, this, this_record)
            }
            Self::Element {
                base: field_base,
                field,
                index,
            } if shape == MEMO_ELEMENT => {
                element_hit(vm, field_base, field, index, arguments, this, this_record)
            }
            Self::Length { base, field } if shape == MEMO_LENGTH => {
                length_hit(vm, base, field, arguments, this, this_record)
            }
            Self::Nested {
                base: field_base,
                field,
                second,
            } if shape == MEMO_NESTED => {
                nested_hit(vm, field_base, field, second, arguments, this, this_record)
            }
            _ => None,
        }
    }
}

/// The memo form of a nested read of field site `site`: its first field, then its second, or the
/// array's length when the second is `length`.
fn nested_memo_of(vm: &Vm, code: &ResidualProgram, site: u32) -> MemoLeaf {
    // SAFETY: a nested record of the running program names its site.
    let site = unsafe { code.field_sites.get_unchecked(site as usize) };
    let (base, field) = (site.base.0, vm.field_cache_entry(site.first.1));
    match site.second {
        None => MemoLeaf::Field { base, field },
        Some((atom, _)) if atom == vm.atom_state.length_atom => MemoLeaf::Length { base, field },
        Some((_, second)) => MemoLeaf::Nested {
            base,
            field,
            second: vm.field_cache_entry(second),
        },
    }
}

/// The element hit of a memo: its array's dense element the parameter `index` names.
#[inline]
fn element_hit(
    vm: &Vm,
    base: u16,
    field: quench_runtime::vm::FieldCache,
    index: u16,
    arguments: ReadArguments,
    this: Value,
    this_record: Option<&quench_runtime::tier_surface::Object>,
) -> Option<Value> {
    let array = memo_first_step(vm, field, base, arguments, this, this_record)?;
    vm.direct_dense_element(array, arguments.get(index)?)
}

/// The length hit of a memo: the `length` of its field's array.
#[inline]
fn length_hit(
    vm: &Vm,
    base: u16,
    field: quench_runtime::vm::FieldCache,
    arguments: ReadArguments,
    this: Value,
    this_record: Option<&quench_runtime::tier_surface::Object>,
) -> Option<Value> {
    let array = memo_first_step(vm, field, base, arguments, this, this_record)?;
    vm.array_length_field(array, vm.atom_state.length_atom)
}

/// The nested hit of a memo: its field's object's own field `second`.
#[inline]
fn nested_hit(
    vm: &Vm,
    base: u16,
    field: quench_runtime::vm::FieldCache,
    second: quench_runtime::vm::FieldCache,
    arguments: ReadArguments,
    this: Value,
    this_record: Option<&quench_runtime::tier_surface::Object>,
) -> Option<Value> {
    #[cfg(feature = "profile-field-primitives")]
    vm.core
        .profile
        .field_primitives
        .hit(quench_runtime::profile::field_primitives::Path::MemoPairAttempt);
    let object = memo_first_step(vm, field, base, arguments, this, this_record)?;
    #[cfg(feature = "profile-field-primitives")]
    vm.core
        .profile
        .field_primitives
        .hit(quench_runtime::profile::field_primitives::Path::MemoPairFirstHit);
    let value = vm.record_field_formed_hit(second, object);
    #[cfg(feature = "profile-field-primitives")]
    if value.is_some() {
        vm.core
            .profile
            .field_primitives
            .hit(quench_runtime::profile::field_primitives::Path::MemoPairHit);
    }
    value
}

#[quench_macros::ext(MemoReadOps1)]
impl MemoRead {
    /// Its memo shape (`MEMO_FIELD` .. `MEMO_FORWARD`).
    fn shape(&self) -> u8 {
        match self {
            Self::Leaf(read) => read.shape(),
            Self::Forward { read, .. } => MEMO_FORWARD | read.shape(),
        }
    }
}
