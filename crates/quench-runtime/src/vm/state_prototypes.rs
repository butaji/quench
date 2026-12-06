//! Intrinsic prototype slots of a Vm's realm.

use super::*;

/// %-prototypes of the active realm, which realm switches re-derive.
#[quench_macros::test_visible]
pub struct Prototypes {
    pub object_proto: Value,
    pub(super) function_proto: Value,
    pub array_proto: Value,
    /// %String.prototype% of the current realm; primitive string property
    /// reads use it directly, so realm switches re-derive it.
    pub string_proto: Value,
    /// %Promise.prototype% of the current realm, which every promise allocation takes
    /// (`Vm::promise_object_with_parent`); it follows the active realm as `string_proto` does.
    pub(super) promise_proto: Value,
    /// %Promise% of the current realm (`Vm::intrinsic_promise_constructor`), kept beside the
    /// intrinsics table's entry and following the active realm with `promise_proto`.
    pub(super) promise_constructor: Value,
    /// %Number.prototype% of the main realm: a number primitive's field read takes it
    /// through the site's cache as a string's takes `string_proto`.
    pub(super) number_proto: Value,
    pub(super) array_buffer_proto: Value,
    pub(super) shared_array_buffer_proto: Value,
    pub(super) typed_array_proto: Value,
    /// Each typed-array kind's prototype in the active realm, by discriminant (`TypedArrayKind as usize`):
    /// one list that construction, installation, GC roots and the snapshot all read.
    pub(super) typed_array_protos: [Value; crate::heap::TypedArrayKind::COUNT],
    pub data_view_proto: Value,
    pub map_proto: Value,
    pub set_proto: Value,
    pub(super) shadow_realm_proto: Value,
    pub weak_map_proto: Value,
    pub weak_set_proto: Value,
    pub(super) weak_ref_proto: Value,
    pub(super) finalization_registry_proto: Value,
    pub(super) regexp_proto: Value,
    pub temporal_plain_date_proto: Value,
    pub temporal_plain_time_proto: Value,
    pub temporal_plain_month_day_proto: Value,
    pub temporal_plain_year_month_proto: Value,
}

impl Prototypes {
    pub(super) fn new() -> Self {
        Self {
            object_proto: Value::NULL,
            function_proto: Value::NULL,
            array_proto: Value::NULL,
            string_proto: Value::NULL,
            promise_proto: Value::NULL,
            promise_constructor: Value::NULL,
            number_proto: Value::NULL,
            array_buffer_proto: Value::NULL,
            shared_array_buffer_proto: Value::NULL,
            typed_array_proto: Value::NULL,
            typed_array_protos: [Value::NULL; crate::heap::TypedArrayKind::COUNT],
            data_view_proto: Value::NULL,
            map_proto: Value::NULL,
            set_proto: Value::NULL,
            shadow_realm_proto: Value::NULL,
            weak_map_proto: Value::NULL,
            weak_set_proto: Value::NULL,
            weak_ref_proto: Value::NULL,
            finalization_registry_proto: Value::NULL,
            regexp_proto: Value::NULL,
            temporal_plain_date_proto: Value::NULL,
            temporal_plain_time_proto: Value::NULL,
            temporal_plain_month_day_proto: Value::NULL,
            temporal_plain_year_month_proto: Value::NULL,
        }
    }
}

/// %-prototypes of the iterator and generator families.
#[quench_macros::test_visible]
pub struct IterationPrototypes {
    pub(super) array_iterator_proto: Value,
    pub(super) map_iterator_proto: Value,
    pub(super) set_iterator_proto: Value,
    pub(super) iterator_proto: Value,
    pub(super) string_iterator_proto: Value,
    pub(super) regexp_string_iterator_proto: Value,
    pub(super) generator_proto: Value,
    pub(super) iterator_helper_proto: Value,
    pub(super) wrap_for_valid_iterator_proto: Value,
    pub(super) async_iterator_proto: Value,
    pub(super) async_generator_proto: Value,
    pub(super) async_from_sync_iterator_proto: Value,
}

impl IterationPrototypes {
    pub(super) fn new() -> Self {
        Self {
            array_iterator_proto: Value::NULL,
            map_iterator_proto: Value::NULL,
            set_iterator_proto: Value::NULL,
            iterator_proto: Value::NULL,
            string_iterator_proto: Value::NULL,
            regexp_string_iterator_proto: Value::NULL,
            generator_proto: Value::NULL,
            iterator_helper_proto: Value::NULL,
            wrap_for_valid_iterator_proto: Value::NULL,
            async_iterator_proto: Value::NULL,
            async_generator_proto: Value::NULL,
            async_from_sync_iterator_proto: Value::NULL,
        }
    }
}
