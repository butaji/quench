use crate::intl_prelude::*;

/// Installs one lazy Intl group: its constructor, prototype and the namespace key it defines.
pub(super) type IntlGroupInstall =
    fn(&mut Vm, &ResidualProgram, Value, Value, Value) -> Result<(), JsError>;

/// The Intl namespace's lazy groups in key order: each constructor, the intrinsic its group is
/// known by, and the installer that defines it.
pub(super) const INTL_GROUPS: [(&str, Native, IntlGroupInstall); 10] = [
    (
        "RelativeTimeFormat",
        Native::IntlRelativeTimeFormat,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_relative_time_format_for_realm(intl, global, object_prototype)
        },
    ),
    (
        "Locale",
        Native::IntlLocale,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_locale_for_realm(intl, global, object_prototype)
        },
    ),
    (
        "NumberFormat",
        Native::IntlNumberFormat,
        |vm, _, intl, global, object_prototype| {
            vm.install_number_format_for_realm(intl, global, object_prototype)
        },
    ),
    (
        "Collator",
        Native::IntlCollator,
        |vm, program, intl, global, object_prototype| {
            vm.install_intl_collator_for_realm(program, intl, global, object_prototype)
        },
    ),
    (
        "PluralRules",
        Native::IntlPluralRules,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_plural_rules_for_realm(intl, global, object_prototype)
        },
    ),
    (
        "DateTimeFormat",
        Native::IntlDateTimeFormat,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_date_time_format_for_realm(intl, global, object_prototype)
        },
    ),
    (
        "DisplayNames",
        Native::IntlDisplayNames,
        |vm, program, intl, global, object_prototype| {
            vm.install_intl_display_names_for_realm(program, intl, global, object_prototype)
        },
    ),
    (
        "DurationFormat",
        Native::IntlDurationFormat,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_duration_format_for_realm(intl, global, object_prototype)
        },
    ),
    (
        "ListFormat",
        Native::IntlListFormat,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_list_format_for_realm(intl, global, object_prototype)
        },
    ),
    (
        "Segmenter",
        Native::IntlSegmenter,
        |vm, _, intl, global, object_prototype| {
            vm.install_intl_segmenter_for_realm(intl, global, object_prototype)
        },
    ),
];
