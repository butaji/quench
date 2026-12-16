#![allow(private_interfaces)]

pub mod dispatch;
pub mod intl_collator;
pub mod intl_datetime;
pub mod intl_datetime_parts;
pub mod intl_display_names;
pub mod intl_duration_format;
pub mod intl_list_format;
pub mod intl_namespace;
pub mod intl_number;
pub mod intl_plural_rules;
pub mod intl_relative;
pub mod intl_segmenter;
pub mod option_read;
pub mod temporal;
pub mod temporal_date;
pub mod temporal_date_arithmetic;
pub mod temporal_date_difference;
pub mod temporal_date_parse;
pub mod temporal_date_projection;
pub mod temporal_date_time;
pub mod temporal_date_time_difference;
pub mod temporal_difference_options;
pub mod temporal_instant;
pub mod temporal_instant_difference;
pub mod temporal_instant_format;
pub mod temporal_instant_round;
pub mod temporal_plain_date_time_conversion;
pub mod temporal_plain_time;
pub mod temporal_zoned_date_time;

/// What every layer module sees: the VM core, the layer's modules and its extension traits.
#[allow(unused_imports)]
pub(crate) mod intl_prelude {
    pub use quench_runtime::vm::intl_core::Collation;
    pub use quench_runtime::vm::*;
    // The names the VM core's modules import (`quench-runtime/src/vm.rs`), which its submodules saw.
    pub use crate::dispatch::IntlTemporalDispatch;
    pub use crate::intl_collator;
    pub use crate::intl_collator::IntlCollatorVm;
    pub use crate::intl_datetime;
    pub use crate::intl_datetime::IntlDatetimeVm;
    pub use crate::intl_datetime_parts;
    pub use crate::intl_display_names;
    pub use crate::intl_display_names::IntlDisplayNamesVm;
    pub use crate::intl_duration_format;
    pub use crate::intl_duration_format::IntlDurationFormatVm;
    pub use crate::intl_list_format;
    pub use crate::intl_list_format::IntlListFormatVm;
    pub use crate::intl_namespace;
    pub(crate) use crate::intl_namespace::IntlNamespaceLocaleVm;
    pub use crate::intl_namespace::IntlNamespaceVm;
    pub use crate::intl_number;
    pub use crate::intl_number::IntlNumberVm;
    pub(crate) use crate::intl_number::{
        IntlNumberFormatVm, IntlNumberOptionsVm, IntlNumberPartsVm, IntlNumberRangeVm,
        IntlNumberResolvedVm,
    };
    pub use crate::intl_plural_rules;
    pub(crate) use crate::intl_plural_rules::IntlPluralRulesSelectVm;
    pub use crate::intl_plural_rules::IntlPluralRulesVm;
    pub use crate::intl_relative;
    pub use crate::intl_relative::IntlRelativeVm;
    pub use crate::intl_segmenter;
    pub use crate::intl_segmenter::IntlSegmenterVm;
    pub use crate::temporal;
    pub(crate) use crate::temporal::ClockField;
    pub use crate::temporal::TemporalVm;
    pub(crate) use crate::temporal::TemporalPrototype;
    pub use crate::temporal::native::TemporalDurationNativeVm;
    pub use crate::temporal::now::TemporalNowVm;
    pub use crate::temporal_date;
    pub use crate::temporal_date::TemporalDateVm;
    pub use crate::temporal_date::fields::TemporalDateFieldsVm;
    pub use crate::temporal_date::from::TemporalDateFromVm;
    pub use crate::temporal_date::getters::TemporalDateGettersVm;
    pub use crate::temporal_date::install::TemporalDateInstallVm;
    pub use crate::temporal_date::native::TemporalDateNativeVm;
    pub use crate::temporal_date::with::TemporalDateWithVm;
    pub use crate::temporal_date_arithmetic;
    pub use crate::temporal_date_arithmetic::TemporalDateArithmeticVm;
    pub use crate::temporal_date_difference;
    pub use crate::temporal_date_difference::TemporalDateDifferenceVm;
    pub use crate::temporal_date_parse;
    pub use crate::temporal_date_projection;
    pub use crate::temporal_date_projection::TemporalDateProjectionVm;
    pub use crate::temporal_date_time;
    pub use crate::temporal_date_time::TemporalDateTimeVm;
    pub use crate::temporal_date_time::arithmetic::TemporalDateTimeArithmeticVm;
    pub use crate::temporal_date_time::fields::TemporalDateTimeFieldsVm;
    pub use crate::temporal_date_time::from::TemporalDateTimeFromVm;
    pub use crate::temporal_date_time::install::TemporalDateTimeInstallVm;
    pub use crate::temporal_date_time::native::TemporalDateTimeNativeVm;
    pub use crate::temporal_date_time_difference;
    pub use crate::temporal_date_time_difference::TemporalDateTimeDifferenceVm;
    pub use crate::temporal_instant;
    pub use crate::temporal_instant::TemporalInstantVm;
    pub use crate::temporal_instant_difference;
    pub use crate::temporal_instant_format;
    pub use crate::temporal_instant_round;
    pub use crate::temporal_plain_date_time_conversion;
    pub use crate::temporal_plain_time;
    pub use crate::temporal_plain_time::TemporalPlainTimeVm;
    pub use crate::temporal_zoned_date_time;
    pub use crate::temporal_zoned_date_time::arithmetic::TemporalZonedDateTimeArithmeticVm;
    pub use crate::temporal_zoned_date_time::construct::TemporalZonedDateTimeConstructVm;
    pub use crate::temporal_zoned_date_time::difference::TemporalZonedDateTimeDifferenceVm;
    pub use crate::temporal_zoned_date_time::difference_options::TemporalZonedDateTimeDifferenceOptionsVm;
    pub use crate::temporal_zoned_date_time::getters::TemporalZonedDateTimeGettersVm;
    pub use crate::temporal_zoned_date_time::native::TemporalZonedDateTimeNativeVm;
    pub use crate::temporal_zoned_date_time::options::TemporalZonedDateTimeOptionsVm;
    pub use crate::temporal_zoned_date_time::property_bag::TemporalZonedDateTimePropertyBagVm;
    pub use crate::temporal_zoned_date_time::round::TemporalZonedDateTimeRoundVm;
    pub use crate::temporal_zoned_date_time::string::TemporalZonedDateTimeStringVm;
    pub use crate::temporal_zoned_date_time::with::TemporalZonedDateTimeWithVm;
    pub use crate::temporal_zoned_date_time::with_fields::TemporalZonedDateTimeWithFieldsVm;
    pub(crate) use crate::intl_datetime::{IntlDatetimeFormatVm, IntlDatetimeRangeVm, IntlDatetimeResolvedVm};
    pub(crate) use crate::intl_plural_rules::IntlPluralRulesResolvedVm;
    pub(crate) use crate::temporal_date_projection::{TemporalPlainMonthDayVm, TemporalPlainYearMonthVm};
    pub(crate) use crate::temporal_date_time::getters::TemporalDateTimeGettersVm;
    pub(crate) use crate::temporal::bag_fields::{
        BagConversion, BagField, BagFields, BagFieldsVm, BagSpec, DATE_WITH_FIELDS, YEAR_MONTH_WITH_FIELDS,
    };
    pub(crate) use crate::temporal::calendar_getters::{
        CalendarGetter, CalendarGettersVm, CalendarView, getter_row, known_getter,
    };
    pub(crate) use crate::temporal_date_time::with::TemporalDateTimeWithVm;
    pub(crate) use crate::temporal_plain_time::{
        TemporalPlainTimeDifferenceVm, TemporalPlainTimeStringVm, TemporalPlainTimeWithVm,
    };
    pub use quench_intl::CalendarId;
    pub use quench_runtime::Value;
    pub use quench_runtime::bytecode::MAX_ARRAY_LENGTH;
    pub use quench_runtime::bytecode::{
        Atom, AtomTable, Constant, DispatchClass, FieldBase, Instr, LEXICAL_THIS_BINDING,
        NEW_TARGET_BINDING, Op, Operand, Register, ResidualProgram, WideInstruction,
    };
    pub use quench_runtime::host::{CapabilityId, Host, HostContext};
    pub use quench_runtime::library_surface::CellKind;
    pub use quench_runtime::library_surface::{
        CallSiteLocation, CallSiteName, CallSiteRecord, Cell, FunctionKind, FunctionRecord,
        GcTraceKind, Heap, IteratorConsumer, IteratorHelper, IteratorKind, IteratorRecord, Native,
        Object, ProtoLink, ProxyKind, RootId, StackData, TypedArrayKind, WeakHandle,
    };
    pub use quench_runtime::staged::add_plan::{
        AddSite, Transition, concrete_add_property, concrete_set_function_name,
    };
    pub use quench_runtime::staged::field_cache_layout::{self, FieldCacheWords};
    pub use quench_runtime::staged::layout_offsets::NATIVE_FIELD_CACHE_LAYOUT;
    pub use quench_runtime::units::MAX_SAFE_INTEGER;
    pub use quench_runtime::value::number_to_u32;
    pub use quench_runtime::vm::activation::{
        CallCompletion, CallOrigin, ConstructionTarget, TrapAccess, TrapCheck,
    };
    pub use quench_runtime::vm::atom_set::{AtomSet, IndexAtoms};
    pub use quench_runtime::vm::atomics::HostAgentState;
    pub use quench_runtime::vm::call_arguments::CallArguments;
    pub use quench_runtime::vm::call_printer::{freeze_call_sites, freeze_source_call_sites};
    pub use quench_runtime::vm::engine_types::AHEAD_BUILD_ID_PREFIX;
    pub use quench_runtime::vm::engine_types::InstanceRecord;
    pub use quench_runtime::vm::engine_types::{copy_arguments, fill_window as fill_registers};
    pub use quench_runtime::vm::group_by::GroupByKind;
    pub use quench_runtime::vm::json::json_literal_length;
    pub use quench_runtime::vm::object::AtomClass;
    pub use quench_runtime::vm::object_static::array_index;
    pub use quench_runtime::vm::pending_job::PendingJob;
    pub use quench_runtime::vm::program_store::ProgramId;
    pub use quench_runtime::vm::program_store::{ModuleImport, ProgramStore};
    pub use quench_runtime::vm::promise::PromiseRuntime;
    pub use quench_runtime::vm::property_definition::PropertyDefinitionKind;
    pub use quench_runtime::vm::property_key::PropertyKey;
    pub use quench_runtime::vm::regexp::RegExpFlags;
    pub use quench_runtime::vm::root_bindings::RootBinding;
    pub use quench_runtime::vm::value_serializer::{ReadHooks, WriteHooks};
    pub use quench_runtime::vm::wasm_exception::{js_tag_cell, js_tag_type};
    pub use quench_runtime::vm::well_known_symbols::{WellKnownSymbol, WellKnownSymbols};
    pub use quench_runtime::vm::wtf16::JsString;
    pub use quench_temporal::OptionEnum;
    pub use rustc_hash::{FxHashMap, FxHashSet};
    pub use std::cell::OnceCell;
    pub use std::hash::{Hash, Hasher};
    pub use std::rc::Rc;
}
