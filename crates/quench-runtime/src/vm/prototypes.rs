//! The active realm's builtin prototypes the VM holds (`Prototypes`).

use super::*;

/// The active realm's builtin prototypes and the realm-following values beside them.
#[quench_macros::test_visible]
pub struct Prototypes {
    pub object: Value,
    pub(super) function: Value,
    pub array: Value,
    /// %String.prototype% of the current realm; primitive string property
    /// reads use it directly, so realm switches re-derive it.
    pub string: Value,
    /// %Promise.prototype% of the current realm, which every promise allocation takes
    /// (`Vm::promise_object_with_parent`); it follows the active realm as `string_proto` does.
    pub(super) promise: Value,
    /// %Promise% of the current realm (`Vm::intrinsic_promise_constructor`), kept beside the
    /// intrinsics table's entry and following the active realm with `promise_proto`.
    pub(super) promise_constructor: Value,
    /// %Number.prototype% of the current realm: a number primitive's field read takes it
    /// through the site's cache as a string's takes `string_proto`.
    pub(super) number: Value,
    /// The metadata descriptors (Lua metatables) of string and number primitives. A
    /// descriptor's `__index` table is the primitive's `string` or `number` prototype above,
    /// which its reads and their caches take as `String.prototype`'s.
    pub(super) string_meta: Value,
    pub(super) number_meta: Value,
    pub(super) array_buffer: Value,
    pub(super) shared_array_buffer: Value,
    pub(super) array_iterator: Value,
    pub(super) typed_array: Value,
    /// Each typed-array kind's prototype in the active realm, by discriminant (`TypedArrayKind as usize`):
    /// one list that construction, installation, GC roots and the snapshot all read.
    pub(super) typed_arrays: [Value; crate::heap::TypedArrayKind::COUNT],
    pub data_view: Value,
    pub map: Value,
    pub set: Value,
    pub(super) shadow_realm: Value,
    pub(super) map_iterator: Value,
    pub(super) set_iterator: Value,
    pub weak_map: Value,
    pub weak_set: Value,
    pub(super) weak_ref: Value,
    pub(super) finalization_registry: Value,
    pub(super) iterator: Value,
    pub(super) string_iterator: Value,
    pub(super) regexp_string_iterator: Value,
    pub(super) generator: Value,
    pub(super) iterator_helper: Value,
    pub(super) wrap_for_valid_iterator: Value,
    pub(super) async_iterator: Value,
    pub(super) async_generator: Value,
    pub(super) async_from_sync_iterator: Value,
    pub(super) regexp: Value,
    pub temporal_plain_date: Value,
    pub temporal_plain_time: Value,
    pub temporal_plain_month_day: Value,
    pub temporal_plain_year_month: Value,
    /// The first realm this VM initialized: the creation realm every function record without a
    /// realm override carries (`Vm::record_realm`). Set once and kept, rooted by the GC.
    pub(super) main_realm: Value,
}

impl Prototypes {
    /// %Number.prototype% of the current realm, the holder a number receiver's field read answers from.
    pub fn number(&self) -> Value {
        self.number
    }

    /// Every prototype unset, before a realm installs its intrinsics.
    pub(super) const UNSET: Self = Self {
        object: Value::NULL,
        function: Value::NULL,
        array: Value::NULL,
        string: Value::NULL,
        promise: Value::NULL,
        promise_constructor: Value::NULL,
        number: Value::NULL,
        string_meta: Value::NULL,
        number_meta: Value::NULL,
        array_buffer: Value::NULL,
        shared_array_buffer: Value::NULL,
        array_iterator: Value::NULL,
        typed_array: Value::NULL,
        typed_arrays: [Value::NULL; crate::heap::TypedArrayKind::COUNT],
        data_view: Value::NULL,
        map: Value::NULL,
        set: Value::NULL,
        shadow_realm: Value::NULL,
        map_iterator: Value::NULL,
        set_iterator: Value::NULL,
        weak_map: Value::NULL,
        weak_set: Value::NULL,
        weak_ref: Value::NULL,
        finalization_registry: Value::NULL,
        iterator: Value::NULL,
        string_iterator: Value::NULL,
        regexp_string_iterator: Value::NULL,
        generator: Value::NULL,
        iterator_helper: Value::NULL,
        wrap_for_valid_iterator: Value::NULL,
        async_iterator: Value::NULL,
        async_generator: Value::NULL,
        async_from_sync_iterator: Value::NULL,
        regexp: Value::NULL,
        temporal_plain_date: Value::NULL,
        temporal_plain_time: Value::NULL,
        temporal_plain_month_day: Value::NULL,
        temporal_plain_year_month: Value::NULL,
        main_realm: Value::NULL,
    };
}
