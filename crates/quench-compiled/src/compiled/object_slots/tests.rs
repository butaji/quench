use crate::compiled_unit_tests::prelude::*;
use quench_runtime::staged::machine::{Binary, Lane, MachineScalar, Relation, Unary};
use quench_runtime::tier_surface::PlainPropertyStorage;
use quench_runtime::vm::engine_types::NativeFieldLoad;
use quench_runtime::vm::engine_types::InheritedConstant;
use crate::compiled::object_slots::emit::Emit;
use quench_runtime::staged::Stage as _;
use quench_runtime::staged::machine::{
    MachineAccess as _, MachineFlow as _, MachineScalar as _, MachineStage,
};
use quench_runtime::vm::specializer::Specializer as _;

use crate::compiled::object_slots::*;
use quench_edge::ShapeId;
use quench_rows::Dep;
use quench_rows::specialization::{Observed, Site, SiteFact};
use quench_runtime::vm::specializations::Specializations;

/// A holderless load of `shape` at slot 0, minted as its cache site's shape specialization; `None` where the
/// specialization is refused (a shape id past the fact's payload, such as a dictionary or missing receiver).
fn shape_field_load(shape: u32) -> Option<NativeFieldLoad> {
    // The test names its shapes by their raw ids, as an image's table does.
    let shape = ShapeId::from_raw(shape);
    let specialization = Specializations::default()
        .observe(
            Site::cache(0, 0),
            Dep::shape(shape),
            (SiteFact::Shape(shape), Observed::Shape(shape)),
        )?
        .specialization();
    Some(NativeFieldLoad {
        specialization,
        cache: 0,
        holder: None,
        slot: 0,
        storage_len: 1,
        storage: None,
        ty: quench_runtime::typed_ir::Type::ANY,
        slot_layout: None,
        inherited: None,
        function_shape: false,
        formed: None,
        holder_id: None,
        absent: false,
    })
}

#[test]
fn direct_field_plans_reject_dictionary_and_missing_receiver_shapes() {
    let field = shape_field_load(0).expect("shape 0 is a provable specialization");
    assert!(field.valid());
    for shape in [
        quench_runtime::vm::NO_FIELD_RECEIVER,
        quench_runtime::value_vec::DICTIONARY_STORAGE,
        quench_runtime::value_vec::DICTIONARY_STORAGE | 1,
    ] {
        if let Some(load) = shape_field_load(shape) {
            assert!(!load.valid());
        }
    }
    let target = Specializations::default()
        .observe(
            Site::cache(0, 0),
            Dep::shape(ShapeId::from_raw(0)),
            (SiteFact::Target(0), Observed::Target(0)),
        )
        .expect("a target fact is provable")
        .specialization();
    assert!(!NativeFieldLoad { specialization: target, ..field }.valid());
}
