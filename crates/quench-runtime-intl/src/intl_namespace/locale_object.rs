use super::likely::{maximize_locale, minimize_locale};
use super::tags::{
    MIN_VARIANT_LENGTH, apply_locale_base_option, canonical_locale, is_region_part,
    is_script_subtag, locale_base_name, normalize_first_day_option, option_value,
    set_unicode_keyword, unicode_locale_keyword,
};
use super::*;

const WEEKDAY_SUNDAY: f64 = 7.0;
const WEEKDAY_MONDAY: f64 = 1.0;
const WEEKDAY_TUESDAY: f64 = 2.0;
const WEEKDAY_WEDNESDAY: f64 = 3.0;
const WEEKDAY_THURSDAY: f64 = 4.0;
const WEEKDAY_FRIDAY: f64 = 5.0;
const WEEKDAY_SATURDAY: f64 = 6.0;
const WEEKDAY_NUMBERS: &[(&str, f64)] = &[
    ("sun", WEEKDAY_SUNDAY),
    ("mon", WEEKDAY_MONDAY),
    ("tue", WEEKDAY_TUESDAY),
    ("wed", WEEKDAY_WEDNESDAY),
    ("thu", WEEKDAY_THURSDAY),
    ("fri", WEEKDAY_FRIDAY),
    ("sat", WEEKDAY_SATURDAY),
];
const SUNDAY_FIRST_REGIONS: &[&str] = &["US", "CA", "JP", "MX", "BR", "PH"];
const FRIDAY_SATURDAY_WEEKEND_REGIONS: &[&str] = &[
    "AE", "BH", "DJ", "DZ", "EG", "IQ", "IR", "JO", "KW", "LY", "OM", "QA", "SA", "SD", "SY", "YE",
];
const RIGHT_TO_LEFT_LANGUAGES: &[&str] = &["ar", "fa", "he", "ps", "ur"];
const AMERICA_TIME_ZONE_PREFIX: &str = "America/";
const LOCALE_BASE_OPTIONS: [&str; 4] = ["language", "script", "region", "variants"];
const CONSTRUCTOR_OPTIONS: [&str; 11] = [
    "language",
    "script",
    "region",
    "variants",
    "calendar",
    "collation",
    "hourCycle",
    "firstDayOfWeek",
    "caseFirst",
    "numeric",
    "numberingSystem",
];
const HOUR_CYCLES: [&str; 4] = ["h11", "h12", "h23", "h24"];
const CASE_FIRST_VALUES: [&str; 3] = ["upper", "lower", "false"];

/// The parts of a locale's base name that the Intl.Locale getters report.
pub(crate) struct LocaleFields<'a> {
    pub(crate) language: &'a str,
    pub(crate) script: Option<&'a str>,
    pub(crate) region: Option<&'a str>,
    pub(crate) variants: Vec<&'a str>,
}

impl<'a> LocaleFields<'a> {
    pub(crate) fn of(base: &'a str) -> Self {
        let parts = base.split('-').collect::<Vec<_>>();
        let language = parts.first().copied().unwrap_or_default();
        let script = parts
            .iter()
            .skip(1)
            .find(|part| is_script_subtag(part))
            .copied();
        let region = parts
            .iter()
            .skip(1)
            .find(|part| is_region_part(part))
            .copied();
        let variants = parts
            .iter()
            .skip(1)
            .filter(|part| {
                part.len() >= MIN_VARIANT_LENGTH && Some(**part) != script && Some(**part) != region
            })
            .copied()
            .collect();
        Self {
            language,
            script,
            region,
            variants,
        }
    }
}

fn weekday_number(day: &str) -> f64 {
    WEEKDAY_NUMBERS
        .iter()
        .find(|(name, _)| *name == day)
        .map_or(WEEKDAY_MONDAY, |&(_, number)| number)
}

fn week_first_day(region: &str) -> f64 {
    if SUNDAY_FIRST_REGIONS.contains(&region) {
        WEEKDAY_SUNDAY
    } else {
        WEEKDAY_MONDAY
    }
}

#[quench_macros::ext(IntlNamespaceLocaleVm)]
impl Vm {
    pub(crate) fn canonical_locale_list(
        &mut self,
        p: &ResidualProgram,
        locales: Option<Value>,
    ) -> Result<Vec<String>, JsError> {
        self.with_call_roots(locales, |vm| {
            let Some(locales) = locales.filter(|value| !value.is_undefined()) else {
                return Ok(Vec::new());
            };
            if let Some(locale) = vm.hidden_string(locales, INTL_LOCALE_SLOT) {
                return Ok(vec![vm.canonical_or_range_error(p, &locale)?]);
            }
            if vm.heap_reads().is_string(locales) {
                let locale = vm.to_string(p, locales)?;
                return Ok(vec![vm.canonical_or_range_error(p, &locale)?]);
            }
            if locales.is_null() {
                return Err(vm.type_error(p, "locales must not be null".into()));
            }
            let object = vm.box_object(locales)?;
            vm.with_call_roots([object], |vm| vm.canonical_array_locales(p, object))
        })
    }

    fn canonical_or_range_error(
        &mut self,
        p: &ResidualProgram,
        tag: &str,
    ) -> Result<String, JsError> {
        canonical_locale(tag).ok_or_else(|| self.range_error(p, "invalid locale identifier".into()))
    }

    /// The canonical form of a tag the `Intl.Locale` constructor builds.
    fn canonical_language_tag(
        &mut self,
        p: &ResidualProgram,
        tag: &str,
    ) -> Result<String, JsError> {
        canonical_locale(tag).ok_or_else(|| self.range_error(p, "invalid language tag".into()))
    }

    fn canonical_array_locales(
        &mut self,
        p: &ResidualProgram,
        object: Value,
    ) -> Result<Vec<String>, JsError> {
        let mut canonical = Vec::<String>::new();
        let length = self.array_like_length(p, object)?;
        for index in 0..length {
            let key = Value::number(index as f64);
            if !self.has_property(p, object, key)? {
                continue;
            }
            let value = self.get_index(p, object, key)?;
            let tag = self.locale_tag_string(p, value)?;
            let locale = self.canonical_or_range_error(p, &tag)?;
            if !canonical.contains(&locale) {
                canonical.push(locale);
            }
        }
        Ok(canonical)
    }

    fn locale_tag_string(&mut self, p: &ResidualProgram, value: Value) -> Result<String, JsError> {
        if !self.heap_reads().is_string(value) && !self.is_object_like(value) {
            return Err(self.type_error(p, "locale tag must be a string or object".into()));
        }
        match self.hidden_string(value, INTL_LOCALE_SLOT) {
            Some(locale) => Ok(locale),
            None => self.to_string(p, value),
        }
    }

    fn locale_in_current_realm(&mut self, locale: String) -> Result<Value, JsError> {
        let prototype = self.realm.intrinsics.intl_required(
            self.realm.globals,
            IntlIntrinsic::LocalePrototype,
            "Intl.Locale prototype",
        )?;
        self.new_intl_locale_object(prototype, locale)
    }

    /// Reads the receiver's tag and the fields its base name parses to, then runs `read` on them.
    fn with_locale_fields<T>(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        read: impl FnOnce(&mut Self, &ResidualProgram, &str, &LocaleFields) -> Result<T, JsError>,
    ) -> Result<T, JsError> {
        let locale = self
            .hidden_string(this, INTL_LOCALE_SLOT)
            .ok_or_else(|| self.type_error(p, "incompatible Intl.Locale receiver".into()))?;
        let base = locale_base_name(&locale);
        let fields = LocaleFields::of(&base);
        read(self, p, &locale, &fields)
    }

    pub(crate) fn intl_locale_to_string(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.with_locale_fields(p, this, |vm, _, locale, _| {
            Ok(vm.allocate_string(locale.to_owned().into()))
        })
    }

    pub(crate) fn intl_locale_maximize(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.with_locale_fields(p, this, |vm, _, locale, _| {
            vm.locale_in_current_realm(maximize_locale(locale))
        })
    }

    pub(crate) fn intl_locale_minimize(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.with_locale_fields(p, this, |vm, _, locale, _| {
            vm.locale_in_current_realm(minimize_locale(locale))
        })
    }

    pub(crate) fn intl_locale_numeric(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.with_locale_fields(p, this, |_, _, locale, _| {
            Ok(
                if unicode_locale_keyword(locale, "kn").is_some_and(|value| value != "false") {
                    Value::TRUE
                } else {
                    Value::FALSE
                },
            )
        })
    }

    pub(crate) fn intl_locale_get_time_zones(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.with_locale_fields(p, this, |vm, _, _, fields| vm.locale_time_zones(fields.region))
    }

    pub(crate) fn intl_locale_get_text_info(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.with_locale_fields(p, this, |vm, _, _, fields| vm.locale_text_info(fields.language))
    }

    pub(crate) fn intl_locale_get_week_info(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.with_locale_fields(p, this, |vm, p, locale, fields| {
            vm.locale_week_info(p, locale, fields.region)
        })
    }

    /// A list getter: the value of one extension keyword, or its default, as a one-item array.
    pub(crate) fn intl_locale_keyword_list(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        key: &str,
        default: &str,
    ) -> Result<Value, JsError> {
        self.with_locale_fields(p, this, |vm, _, locale, _| {
            let value = unicode_locale_keyword(locale, key).unwrap_or_else(|| default.into());
            Ok(vm.string_array(vec![value]))
        })
    }

    /// A text getter: the text `read` finds in the tag, or `undefined` when it has none.
    pub(crate) fn intl_locale_text_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        read: fn(&str, &LocaleFields) -> Option<String>,
    ) -> Result<Value, JsError> {
        self.with_locale_fields(p, this, |vm, _, locale, fields| {
            Ok(match read(locale, fields) {
                Some(text) => vm.allocate_string(text.into()),
                None => Value::UNDEFINED,
            })
        })
    }

    fn locale_time_zones(&mut self, region: Option<&str>) -> Result<Value, JsError> {
        if region.is_none() {
            return Ok(Value::UNDEFINED);
        }
        let zones = quench_intl::supported_time_zones()
            .into_iter()
            .filter(|zone| zone.starts_with(AMERICA_TIME_ZONE_PREFIX))
            .collect();
        Ok(self.string_array(zones))
    }

    fn locale_text_info(&mut self, language: &str) -> Result<Value, JsError> {
        let direction = if RIGHT_TO_LEFT_LANGUAGES.contains(&language) {
            "rtl"
        } else {
            "ltr"
        };
        let result = self.object();
        self.set_intl_string_property(result, "direction", direction)?;
        Ok(result)
    }

    fn locale_week_info(
        &mut self,
        p: &ResidualProgram,
        locale: &str,
        region: Option<&str>,
    ) -> Result<Value, JsError> {
        let first_day = unicode_locale_keyword(locale, "fw").as_deref().map_or_else(
            || week_first_day(region.unwrap_or_default()),
            weekday_number,
        );
        let weekend =
            if region.is_some_and(|region| FRIDAY_SATURDAY_WEEKEND_REGIONS.contains(&region)) {
                vec![
                    Value::number(WEEKDAY_FRIDAY),
                    Value::number(WEEKDAY_SATURDAY),
                ]
            } else {
                vec![
                    Value::number(WEEKDAY_SATURDAY),
                    Value::number(WEEKDAY_SUNDAY),
                ]
            };
        let result = self.object();
        self.set_named(p, result, "firstDay", Value::number(first_day))?;
        let weekend = self.new_array(weekend);
        self.set_named(p, result, "weekend", weekend)?;
        Ok(result)
    }

    fn new_intl_locale_object(
        &mut self,
        prototype: Value,
        locale: String,
    ) -> Result<Value, JsError> {
        let result = self.allocate_object(Self::empty_object(prototype));
        self.set_hidden_string(result, INTL_LOCALE_SLOT, &locale)?;
        Ok(result)
    }

    pub(crate) fn intl_locale_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([new_target]), |vm| {
            let prototype = vm.intl_instance_prototype(p, new_target, Native::IntlLocale)?;
            vm.with_call_roots([prototype], |vm| {
                let tag = args.first().copied().unwrap_or(Value::UNDEFINED);
                let tag = vm.locale_tag_string(p, tag)?;
                let options = match args.get(1).copied().filter(|value| !value.is_undefined()) {
                    Some(value) if value.is_null() => {
                        return Err(vm.type_error(p, "options must not be null".into()));
                    }
                    Some(value) => Some(vm.box_object(value)?),
                    None => None,
                };
                vm.with_call_roots(options, |vm| {
                    let mut locale = vm.canonical_language_tag(p, &tag)?;
                    if let Some(options) = options {
                        locale = vm.apply_constructor_options(p, options, locale)?;
                    }
                    vm.new_intl_locale_object(prototype, locale)
                })
            })
        })
    }

    fn apply_constructor_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        mut locale: String,
    ) -> Result<String, JsError> {
        for option in CONSTRUCTOR_OPTIONS {
            let atom = self.intern_atom(option);
            let value = self.get_property(p, options, atom)?;
            if value.is_undefined() {
                continue;
            }
            locale = self.apply_constructor_option(p, locale, option, value)?;
        }
        self.canonical_language_tag(p, &locale)
    }

    fn apply_constructor_option(
        &mut self,
        p: &ResidualProgram,
        locale: String,
        option: &str,
        value: Value,
    ) -> Result<String, JsError> {
        if LOCALE_BASE_OPTIONS.contains(&option) {
            return apply_locale_base_option(p, self, &locale, option, value);
        }
        if option == "numeric" {
            let flag = if self.truthy(value) { "true" } else { "false" };
            return Ok(set_unicode_keyword(&locale, "kn", Some(flag)));
        }
        let text = self.to_string(p, value)?;
        let (key, text) = self.constructor_keyword(p, option, text)?;
        Ok(set_unicode_keyword(
            &locale,
            key,
            Some(&text.to_ascii_lowercase()),
        ))
    }

    /// Validates one keyword-valued constructor option and returns its extension key and value.
    fn constructor_keyword(
        &mut self,
        p: &ResidualProgram,
        option: &str,
        text: String,
    ) -> Result<(&'static str, String), JsError> {
        Ok(match option {
            "calendar" => {
                let value = option_value(p, self, option, &text)?;
                ("ca", quench_intl::calendar_alias(&value))
            }
            "hourCycle" => {
                if !HOUR_CYCLES.contains(&text.as_str()) {
                    return Err(self.range_error(p, "invalid hourCycle".into()));
                }
                ("hc", text)
            }
            "caseFirst" => {
                if !CASE_FIRST_VALUES.contains(&text.as_str()) {
                    return Err(self.range_error(p, "invalid caseFirst".into()));
                }
                ("kf", text)
            }
            "firstDayOfWeek" => ("fw", normalize_first_day_option(p, self, &text)?),
            "collation" => ("co", option_value(p, self, option, &text)?),
            "numberingSystem" => ("nu", option_value(p, self, option, &text)?),
            _ => unreachable!(),
        })
    }
}
