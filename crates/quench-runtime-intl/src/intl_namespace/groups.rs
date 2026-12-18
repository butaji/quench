use crate::intl_prelude::*;

/// Installs one lazy Intl group: its constructor, prototype and the namespace key it defines.
pub(super) type IntlGroupInstall =
    fn(&mut Vm, &ResidualProgram, Value, Value, Value) -> Result<(), JsError>;

/// The Intl namespace's lazy groups in key order: each constructor, the intrinsic its group is
/// known by, and the installer that defines it.
pub(super) const INTL_GROUPS: [(quench_runtime::bytecode::Atom, Native, IntlGroupInstall); 10] = [
    (quench_runtime::static_atom!("RelativeTimeFormat"),
        Native::IntlRelativeTimeFormat,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_relative_time_format_for_realm(intl, global, object_prototype)
        },
    ),
    (quench_runtime::static_atom!("Locale"),
        Native::IntlLocale,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_locale_for_realm(intl, global, object_prototype)
        },
    ),
    (quench_runtime::static_atom!("NumberFormat"),
        Native::IntlNumberFormat,
        |vm, _, intl, global, object_prototype| {
            vm.install_number_format_for_realm(intl, global, object_prototype)
        },
    ),
    (quench_runtime::static_atom!("Collator"),
        Native::IntlCollator,
        |vm, program, intl, global, object_prototype| {
            vm.install_intl_collator_for_realm(program, intl, global, object_prototype)
        },
    ),
    (quench_runtime::static_atom!("PluralRules"),
        Native::IntlPluralRules,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_plural_rules_for_realm(intl, global, object_prototype)
        },
    ),
    (quench_runtime::static_atom!("DateTimeFormat"),
        Native::IntlDateTimeFormat,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_date_time_format_for_realm(intl, global, object_prototype)
        },
    ),
    (quench_runtime::static_atom!("DisplayNames"),
        Native::IntlDisplayNames,
        |vm, program, intl, global, object_prototype| {
            vm.install_intl_display_names_for_realm(program, intl, global, object_prototype)
        },
    ),
    (quench_runtime::static_atom!("DurationFormat"),
        Native::IntlDurationFormat,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_duration_format_for_realm(intl, global, object_prototype)
        },
    ),
    (quench_runtime::static_atom!("ListFormat"),
        Native::IntlListFormat,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_list_format_for_realm(intl, global, object_prototype)
        },
    ),
    (quench_runtime::static_atom!("Segmenter"),
        Native::IntlSegmenter,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_segmenter_for_realm(intl, global, object_prototype)
        },
    ),
];
