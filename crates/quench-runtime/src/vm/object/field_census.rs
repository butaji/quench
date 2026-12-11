//! The field-cache census behind the diagnostics: layouts, the megamorphic site census, and the declared field types of a slot.

use super::*;

/// The `Vm::keyed_adds` entry of an add of `atom` to a receiver of `shape`: the high bits of
/// their Fx hash.
#[inline]
pub(super) fn keyed_add_index(shape: u32, atom: Atom) -> usize {
    use std::hash::Hasher;
    let mut hasher = rustc_hash::FxHasher::default();
    hasher.write_u64(u64::from(shape) << u32::BITS | u64::from(atom));
    (hasher.finish() >> (u64::BITS - crate::vm::field_entries::KEYED_ADD_INDEX_BITS)) as usize
}

/// Whether the prototype `holder` has the exact shape `shape` a field cache recorded for a
/// holder. Caches never record a module namespace (`immediate_prototype_data_field`), whose
/// shape no other object shares, so a match is never a namespace and needs no test of it.
#[inline(always)]
pub(super) fn cached_holder_matches(holder: &crate::heap::Object, shape: u32) -> bool {
    let matches = holder.exact_shape() == shape;
    debug_assert!(
        !matches || !holder.is_module_namespace(),
        "a field cache names no module namespace"
    );
    matches
}

/// The slot type seed of `atom`, added to an instance of the class whose constructor is `function`
/// of `p`, from its declared field type (`DeclaredTypes::declared_field`): the class's constructor
/// carries the class's source span, whose start names the class. `None` where the declaration
/// holds no fact: no declaration, an open set (`ANY_LANGUAGES`), an empty set, or a set whose
/// slot class is `SlotType::Tagged` (exactly `Type::ANY`, which a seed would only widen to). // AUDIT(TOD-2540 #41) open work order (do it, then delete this comment; never delete it unfixed): Make this the one field-type function, keyed by the atom and slot recorded at compile time, and have preshaped_receiver call it.
pub(super) fn declared_field_type(
    p: &ResidualProgram,
    function: u32,
    atom: Atom,
) -> Option<crate::typed_ir::Type> {
    let declared = p.declared_types.as_deref()?;
    let class_start = p
        .function_get(function as usize)
        .and_then(|body| body.source_span)
        .map(|span| span.start)?;
    let bits = declared.declared_field(class_start, &p.atoms[atom as usize])?;
    if bits == crate::typed_ir::ANY_LANGUAGES || bits == crate::typed_ir::Languages::EMPTY.bits() {
        return None;
    }
    let ty = crate::typed_ir::Type::languages(bits);
    (crate::typed_ir::SlotType::from_type(ty) != crate::typed_ir::SlotType::Tagged).then_some(ty)
}

/// The layout id of `holder` where it names exactly `shape`, else `NO_FIELD_HOLDER_LAYOUT`: the
/// id a holder entry keeps (`FieldCache::holder_id`). Id 0 is the all-zero header and names no
/// holder, so it stays unset; `layouts::auxiliary` of an id is its shape (`layout_shape`).
#[inline]
pub(super) fn holder_layout_id(holder: &Object, shape: u32) -> u32 {
    let id = holder.layout_id();
    if id != NO_FIELD_HOLDER_LAYOUT && crate::staged::ic::layout_shape(id) == shape {
        id
    } else {
        NO_FIELD_HOLDER_LAYOUT
    }
}

impl Vm {
    /// The shape table as the heap registers it (`Heap::track_slot_representations`).
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::vm) fn shape_layouts(&self) -> Vec<(usize, Option<(u32, usize)>)> {
        crate::vm::shape_record::shape_layouts(&self.shapes)
    }

    /// The polymorphic sites, bucketed by how many entries each recorded.
    pub(in crate::vm) fn megamorphic_site_census(&self) -> FieldSiteCensus {
        let mut census = FieldSiteCensus {
            sizes: [0; FIELD_SITE_BUCKET_BOUNDS.len() + 1],
            own: 0,
            one_slot: 0,
            holders: 0,
            overflowed: 0,
        };
        for set in &self.field.megamorphic {
            let entries: Vec<FieldCache> = match &set.overflow {
                Some(overflow) => {
                    census.overflowed += 1;
                    overflow.values().copied().collect()
                }
                None => set.recorded().copied().collect(),
            };
            census.sizes[field_site_bucket(entries.len())] += 1;
            if entries.iter().all(|entry| entry.holder == NO_FIELD_HOLDER) {
                census.own += 1;
                if entries
                    .windows(FIELD_SITE_PAIR)
                    .all(|pair| pair[0].slot == pair[1].slot)
                {
                    census.one_slot += 1;
                }
            } else {
                census.holders += 1;
            }
        }
        census
    }
}
