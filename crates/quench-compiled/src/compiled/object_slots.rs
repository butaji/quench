//! Physical own-data projections shared by native region consumers.
//!
//! An exact logical shape does not establish its storage encoding. Discharge
//! that separate obligation and the complete slot range once, then use fixed
//! displacements. Layout proofs never freeze writable property contents.

use super::*;
use quench_edge::ShapeId;
use quench_runtime::tier_surface::PlainPropertyStorage;

/// The stage whose residual `staged` operations that address no arena emit into `builder`.
pub fn emit<'a, 'b>(builder: &'a mut Builder<'b>) -> Emit<'a, 'b> {
    Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
    }
}

pub use quench_runtime::vm::engine_types::NativeFieldLoad;

/// Whether the 32-bit header word `shape` is one of `shapes` (sorted, non-empty), a staged rule
/// over the stage's machine (`emitted_words::shape_in_set`).
pub fn shape_in_set(
    builder: &mut Builder<'_>,
    shape: ir::Value,
    shapes: &[ShapeId],
) -> ir::Value {
    quench_runtime::staged::emitted_words::shape_in_set(builder, shape, shapes)
}

pub use quench_runtime::vm::engine_types::InheritedConstant;

#[quench_macros::ext(InheritedConstantOps1)]
impl InheritedConstant {
    /// The chains the values were read through, one per value.
    pub fn chains(
        &self,
    ) -> impl Iterator<Item = quench_runtime::code_dependencies::PrototypeChain> + '_ {
        self.values()
            .iter()
            .zip(self.depths)
            .map(
                |((link, _), depth)| quench_runtime::code_dependencies::PrototypeChain {
                    link: *link,
                    depth,
                },
            )
    }
}

#[quench_macros::ext(NativeFieldLoadOps1)]
impl NativeFieldLoad {
    /// Whether the shape is an ahead image's guess (`ic::SYMBOLIC_SHAPE`), never an observation:
    /// its miss asks the VM's caches and goes on, so no fact of the receiver follows from it, and
    /// its id is a symbol only the guard itself emits.
    pub fn guessed(&self) -> bool {
        self.shape().is_some_and(|shape| shape.raw() & quench_runtime::staged::ic::SYMBOLIC_SHAPE != 0)
    }

    /// Whether this is an ahead image's guess of the own slot of a construction that keeps its values
    /// in a plain arena run (more fields than inline storage holds): its guard compares the record's
    /// layout id with the one the loader resolves (`ImageWord::Layout`, `symbols::guarded_layout`).
    pub fn image_layout(&self) -> bool {
        self.guessed()
            && self.holder.is_none()
            && self.storage.is_none()
            && self.storage_len
                > quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.inline_property_count
    }

    /// Whether this is an ahead image's guess that reads its slot as one class, the class every store
    /// of the field writes (`aot_image::symbols::GuardAccess::read`), under the slot's dependency.
    pub fn closed_typed(&self) -> bool {
        self.guessed() && self.holder.is_none() && self.ty != quench_runtime::typed_ir::Type::ANY
    }

    pub fn slot_dependency(&self) -> Option<quench_runtime::code_dependencies::SlotDependency> {
        use quench_runtime::typed_ir::Type;
        let shape = self.holder.map(ShapeId::from_raw).or(self.shape())?;
        (self.ty != Type::ANY && self.ty != Type::NEVER).then_some(
            quench_runtime::code_dependencies::SlotDependency {
                shape,
                slot: self.slot,
                ty: self.ty,
                layout: self.slot_layout,
            },
        )
    }

    /// Whether a miss of a site's `loads` asks the VM's caches before it leaves: a slot held
    /// by the immediate prototype proves only that prototype, where a deeper holder's read
    /// may answer, and a polymorphic site's other receivers may be cached. A monomorphic
    /// site's inherited constant proves its value exactly; its miss leaves. An ahead image's
    /// shape (`ic::SYMBOLIC_SHAPE`) is the closed world's guess, never an observation: its miss
    /// asks the caches, so a wrong guess costs a compare, never a leave, unless the guess reads its
    /// slot as one class (`closed_typed`), whose miss leaves so the value keeps the class.
    pub fn probes_misses(loads: &[Self]) -> bool {
        if loads
            .iter()
            .any(|load| load.guessed() && !load.closed_typed() && !load.image_layout())
        {
            return true;
        }
        match loads {
            [load] => load.holder.is_some() && load.inherited.is_none(),
            loads => loads.iter().any(|load| load.holder.is_some()),
        }
    }
    pub fn valid(&self) -> bool {
        self.shape().is_some_and(|shape| shape.raw() & quench_runtime::value_vec::DICTIONARY_STORAGE == 0)
            && usize::from(self.slot) < self.storage_len
            && (self.storage != Some(PlainPropertyStorage::PackedInline)
                || self.storage_len
                    <= quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.inline_property_count)
    }
}

pub mod emit;
pub use emit::Emit;
