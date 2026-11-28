//! The writable words an image's code reads by address: the VM values a lowering names (atoms, heap values, shapes,
//! guard and holder words) and the addresses of its run-time structures (entry cells, descriptors, capture words,
//! constant pools, the class-method base). Every slot is one 64-bit word of the image's `__DATA` table; the code reaches
//! its slot by a link-time `adrp/add` pair, so no image text is ever written in the process that runs it.
//!
//! Owner: one table (image lowering, object linking and live linking).

use super::AotImage;
use crate::compiled::RelocKind;

/// One slot of the table: the symbol `(namespace, key)` it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub(crate) namespace: u32,
    pub(crate) key: u32,
}

/// The table `image`'s code names, in first-use order (base bodies, then lane bodies).
pub(crate) struct ValueTable {
    slots: Vec<Slot>,
}

impl ValueTable {
    pub(crate) fn of(image: &AotImage) -> Self {
        let mut slots = Vec::new();
        let mut names = std::collections::BTreeSet::new();
        let mut add = |namespace: u32, key: u32| {
            if is_runtime(namespace) && names.insert((namespace, key)) {
                slots.push(Slot { namespace, key });
            }
        };
        for function in &image.functions {
            for code in std::iter::once(&function.base.code)
                .chain(function.lane.as_ref().map(|lane| &lane.code))
            {
                for relocation in &*code.relocations {
                    add(relocation.namespace, relocation.key);
                }
            }
        }
        Self { slots }
    }

    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }

    pub(crate) fn slots(&self) -> &[Slot] {
        &self.slots
    }

    /// The slot of `(namespace, key)`, or `None` where the code names it as a static address.
    pub(crate) fn index(&self, namespace: u32, key: u32) -> Option<u32> {
        self.slots
            .iter()
            .position(|slot| slot.namespace == namespace && slot.key == key)
            .map(|at| at as u32)
    }
}

/// Whether `namespace` names a word or address the VM fills at load, rather than a static link-time symbol.
pub(crate) fn is_runtime(namespace: u32) -> bool {
    matches!(namespace,
        x if x == RelocKind::Atom as u32
            || x == RelocKind::HeapValue as u32
            || x == RelocKind::Shape as u32
            || x == RelocKind::GuardShape as u32
            || x == RelocKind::HolderLink as u32
            || x == RelocKind::HolderValue as u32
            || x == RelocKind::GuardLayout as u32
            || x == RelocKind::ClassLayout as u32
            || x == RelocKind::EntryCell as u32
            || x == RelocKind::Descriptor as u32
            || x == RelocKind::CaptureWords as u32
            || x == RelocKind::ConstantPool as u32
            || x == RelocKind::ClassMethods as u32
            || x == RelocKind::Invalidation as u32)
}
