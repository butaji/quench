//! The canonical function types: one id per structural function type, across every module a
//! thread instantiates. Two types get the same id exactly when their declarations are
//! equivalent (same recursion group shape and position) or, for an embedder's implicit type,
//! their signatures are equal, so a signature check that finds equal ids needs no walk of
//! declarations, and native code compares one word.

use super::WasmSignature;
use crate::wasm::WasmTypes;
use rustc_hash::FxHashMap;
use std::cell::RefCell;

/// The id of a canonical function type, an index of the table. The two ids at the top of the
/// range are no type: they say what a table element holds instead of a function of a module.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(transparent)]
pub struct CanonicalSignature(u32);

impl CanonicalSignature {
    /// What an element that is the null reference holds.
    #[quench_macros::test_visible]
    pub(crate) const NULL: Self = Self(u32::MAX);
    /// What an element holds when its function's signature is not a canonical id: a host
    /// function, which the VM checks against the expected type.
    pub(crate) const FOREIGN: Self = Self(u32::MAX - 1);
    /// The first id that names no type.
    const RESERVED: u32 = Self::FOREIGN.0;

    /// The id as the word a staged rule compares.
    #[inline]
    pub const fn word(self) -> u64 {
        self.0 as u64
    }
}

/// A canonical type: a declaration of a module's type table, or an embedder's signature.
enum Canonical {
    Declared(WasmTypes, u32),
    Embedded(WasmSignature),
}

impl Canonical {
    /// Whether the type a new entry would hold is this one. An embedder's signature is the
    /// final function type alone in its group with no supertype (`WasmTypes::implicit_function`),
    /// so it and such a declaration are one type.
    fn is(&self, declaration: Option<(&WasmTypes, u32)>, shape: &WasmSignature) -> bool {
        match (self, declaration) {
            (Self::Declared(types, index), Some((other, other_index))) => {
                types.equivalent(*index as usize, other, other_index as usize)
            }
            (Self::Embedded(signature), None) => signature == shape,
            (Self::Declared(types, index), None) => {
                types.matches_implicit_function(*index as usize, shape)
            }
            (Self::Embedded(signature), Some((other, other_index))) => {
                other.matches_implicit_function(other_index as usize, signature)
            }
        }
    }
}

/// The bucket of a type: the fingerprint of its declaration (`WasmTypes::fingerprint`), or, for
/// an embedder's signature and the declarations that are one with it, the hash of its value
/// types, so the two meet in one bucket.
fn bucket_key(declaration: Option<(&WasmTypes, u32)>, shape: &WasmSignature) -> (bool, u64) {
    use std::hash::{Hash, Hasher};
    let implicit = |params: &mut dyn Iterator<Item = wasmparser::ValType>,
                    results: &mut dyn Iterator<Item = wasmparser::ValType>| {
        let mut hasher = rustc_hash::FxHasher::default();
        params.collect::<Vec<_>>().hash(&mut hasher);
        results.collect::<Vec<_>>().hash(&mut hasher);
        (true, hasher.finish())
    };
    match declaration {
        Some((types, index)) => match types.implicit_function(index as usize) {
            Some((params, results)) => {
                implicit(&mut params.iter().copied(), &mut results.iter().copied())
            }
            None => (false, types.fingerprint(index as usize).unwrap_or(0)),
        },
        None => implicit(
            &mut shape.params.iter().map(|ty| ty.value_type()),
            &mut shape.results.iter().map(|ty| ty.value_type()),
        ),
    }
}

/// Every canonical type, found by the fingerprint of its declaration (`WasmTypes::fingerprint`;
/// none for an embedder's signature), so a type is compared only with the few of its bucket.
#[derive(Default)]
struct CanonicalSignatures {
    types: Vec<Canonical>,
    by_fingerprint: FxHashMap<(bool, u64), Vec<u32>>,
}

impl CanonicalSignatures {
    fn intern(
        &mut self,
        declaration: Option<(&WasmTypes, u32)>,
        shape: &WasmSignature,
    ) -> Option<CanonicalSignature> {
        let key = bucket_key(declaration, shape);
        let bucket = self.by_fingerprint.entry(key).or_default();
        let same = bucket
            .iter()
            .copied()
            .find(|&id| self.types[id as usize].is(declaration, shape));
        if let Some(id) = same {
            return Some(CanonicalSignature(id));
        }
        let id = u32::try_from(self.types.len())
            .ok()
            .filter(|&id| id < CanonicalSignature::RESERVED)?;
        self.types.push(match declaration {
            Some((types, index)) => Canonical::Declared(types.clone(), index),
            None => Canonical::Embedded(shape.clone()),
        });
        bucket.push(id);
        Some(CanonicalSignature(id))
    }
}

thread_local! {
    /// A module's declarations are `Rc`, so the table is the thread's: every VM and pool of a
    /// thread shares it, and a pool never leaves the thread that built it.
    static TABLE: RefCell<CanonicalSignatures> = RefCell::default();
}

/// The canonical id of the function type `declaration` names in its type table, or of the
/// embedder's `shape` where there is none; none where the table is full.
pub(super) fn canonical_signature(
    declaration: Option<(&WasmTypes, u32)>,
    shape: &WasmSignature,
) -> Option<CanonicalSignature> {
    TABLE.with_borrow_mut(|table| table.intern(declaration, shape))
}

#[cfg(test)]
#[path = "canonical/tests.rs"]
mod tests;
