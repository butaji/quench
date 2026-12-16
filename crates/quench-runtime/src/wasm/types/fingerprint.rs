//! Hash each group once, including the fingerprints of earlier groups it references.
//! Equivalent declarations share a bucket. Structural equality resolves collisions.

use super::WasmTypes;
use rustc_hash::FxHasher;
use std::hash::{Hash, Hasher};
use wasmparser::{
    CompositeInnerType, FieldType, HeapType, StorageType, SubType, UnpackedIndex, ValType,
};

/// The hash tag of each composite type kind, so that kinds with equal shapes stay apart.
#[repr(u8)]
enum CompositeKind {
    Func,
    Struct,
    Array,
    Cont,
}

/// The hash tag of each heap type kind, so that abstract, concrete and exact references stay
/// apart.
#[repr(u8)]
enum HeapKind {
    Abstract,
    Concrete,
    Exact,
}

impl WasmTypes {
    /// The fingerprint of declaration `index`: its position and its group's shapes.
    pub(crate) fn fingerprint(&self, index: usize) -> Option<u64> {
        let &(group, member) = self.0.members.get(index)?;
        let mut hasher = FxHasher::default();
        (member, self.0.shapes[group as usize]).hash(&mut hasher);
        Some(hasher.finish())
    }
}

/// Fold the groups in declaration order. External edges can only point backwards.
/// Recursive edges stay inside the current group and are compared by equivalence.
pub(super) fn group_shapes(groups: &[Vec<SubType>], members: &[(u32, u32)]) -> Box<[u64]> {
    let mut shapes = Vec::with_capacity(groups.len());
    for group in groups {
        let prior = Prior {
            shapes: &shapes,
            members,
        };
        let mut hasher = FxHasher::default();
        group.len().hash(&mut hasher);
        for ty in group {
            prior.subtype(ty, &mut hasher);
        }
        shapes.push(hasher.finish());
    }
    shapes.into()
}

struct Prior<'a> {
    shapes: &'a [u64],
    members: &'a [(u32, u32)],
}

impl Prior<'_> {
    fn edge(&self, index: UnpackedIndex, hasher: &mut FxHasher) {
        if let UnpackedIndex::Module(index) = index
            && let Some(&(group, member)) = self.members.get(index as usize)
            && let Some(&shape) = self.shapes.get(group as usize)
        {
            (member, shape).hash(hasher);
        }
    }

    fn subtype(&self, ty: &SubType, hasher: &mut FxHasher) {
        let composite = &ty.composite_type;
        (ty.is_final, composite.shared, ty.supertype_idx.is_some()).hash(hasher);
        (
            composite.descriptor_idx.is_some(),
            composite.describes_idx.is_some(),
        )
            .hash(hasher);
        for edge in [
            ty.supertype_idx,
            composite.descriptor_idx,
            composite.describes_idx,
        ]
        .into_iter()
        .flatten()
        {
            self.edge(edge.unpack(), hasher);
        }
        match &composite.inner {
            CompositeInnerType::Func(function) => {
                (CompositeKind::Func as u8, function.params().len()).hash(hasher);
                function
                    .params()
                    .iter()
                    .chain(function.results())
                    .for_each(|value| self.value_type(*value, hasher));
            }
            CompositeInnerType::Struct(structure) => {
                (CompositeKind::Struct as u8, structure.fields.len()).hash(hasher);
                structure
                    .fields
                    .iter()
                    .for_each(|field| self.field_type(field, hasher));
            }
            CompositeInnerType::Array(array) => {
                (CompositeKind::Array as u8).hash(hasher);
                self.field_type(&array.0, hasher);
            }
            CompositeInnerType::Cont(cont) => {
                (CompositeKind::Cont as u8).hash(hasher);
                self.edge(cont.0.unpack(), hasher);
            }
        }
    }

    fn field_type(&self, field: &FieldType, hasher: &mut FxHasher) {
        field.mutable.hash(hasher);
        match field.element_type {
            StorageType::Val(value) => self.value_type(value, hasher),
            packed => packed.hash(hasher),
        }
    }

    fn value_type(&self, value: ValType, hasher: &mut FxHasher) {
        match value {
            ValType::Ref(reference) => {
                reference.is_nullable().hash(hasher);
                match reference.heap_type() {
                    HeapType::Abstract { shared, ty } => {
                        (HeapKind::Abstract as u8, shared, ty).hash(hasher);
                    }
                    HeapType::Concrete(index) => {
                        (HeapKind::Concrete as u8).hash(hasher);
                        self.edge(index, hasher);
                    }
                    HeapType::Exact(index) => {
                        (HeapKind::Exact as u8).hash(hasher);
                        self.edge(index, hasher);
                    }
                }
            }
            other => other.hash(hasher),
        }
    }
}
