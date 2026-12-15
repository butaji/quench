//! Collect the input slots, departing shapes, field caches and callees of a body and its direct callees.

use super::*;
use quench_edge::ShapeId;
use quench_rows::{Dep, binding::spaces};

pub use quench_runtime::vm::engine_types::LaneDependencies;

#[quench_macros::ext(LaneDependenciesOps1)]
impl LaneDependencies {
    pub fn of(
        loads: impl Iterator<Item = std::rc::Rc<NativeFieldLoad>> + Clone,
        direct: &[DirectCallee],
    ) -> Self {
        let mut slots: Vec<_> = loads
            .clone()
            .filter_map(|load| load.slot_dependency())
            .chain(
                direct
                    .iter()
                    .filter_map(|callee| callee.body.as_ref())
                    .flat_map(|body| body.dependencies.slots.iter().copied()),
            )
            .collect();
        slots.sort_unstable_by_key(|dependency| (dependency.shape, dependency.slot));
        slots.dedup();
        let field_caches = field_cache_owners(loads.clone(), direct);
        // A slot typed as one exact object shape (`Type::direct_object`) holds that shape only while the object in
        // it keeps its shape, so the loaded object's shape departs with the code too.
        let mut departure_shapes: Vec<Dep> = loads
            .flat_map(|load| load.holder.map(ShapeId::from_raw).into_iter().chain(load.ty.object_shape()))
            .map(Dep::shape)
            .chain(
                direct
                    .iter()
                    .filter_map(|callee| callee.body.as_ref())
                    .flat_map(|body| body.dependencies.departure_shapes.iter().copied()),
            )
            .collect();
        departure_shapes.sort_unstable();
        departure_shapes.dedup();
        let callees = direct
            .iter()
            .filter_map(|callee| callee.body.clone())
            .collect();
        Self {
            slots,
            departure_shapes,
            field_caches,
            callees,
        }
    }
}

/// The shapes whose departure retires the body: each loaded object's shape, and the shapes its direct callees depend on.
fn departure_shapes_of(
    loads: impl Iterator<Item = std::rc::Rc<NativeFieldLoad>>,
    direct: &[DirectCallee],
) -> Vec<ShapeId> {
    let mut shapes: Vec<ShapeId> = loads
        .flat_map(|load| load.holder.map(ShapeId::from_raw).into_iter().chain(load.ty.object_shape()))
        .chain(
            direct
                .iter()
                .filter_map(|callee| callee.body.as_ref())
                .flat_map(|body| body.dependencies.departure_shapes.iter().copied()),
        )
        .collect();
    shapes.sort_unstable();
    shapes.dedup();
    shapes
}

/// The field cache sites the loads and the direct callees' bodies read, each once: a step of any of their shape sets
/// retires the body (`LaneDependencies::record`).
fn field_cache_owners(
    loads: impl Iterator<Item = std::rc::Rc<NativeFieldLoad>>,
    direct: &[DirectCallee],
) -> Vec<Dep> {
    let mut owners: Vec<Dep> = loads
        .map(|load| Dep::owner(spaces::FIELD_CACHE, load.cache))
        .chain(
            direct
                .iter()
                .filter_map(|callee| callee.body.as_ref())
                .flat_map(|body| body.dependencies.field_caches.iter().copied()),
        )
        .collect();
    owners.sort_unstable();
    owners.dedup();
    owners
}
