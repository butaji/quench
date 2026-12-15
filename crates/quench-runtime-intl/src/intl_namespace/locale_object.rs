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
struct LocaleFields<'a> {
    language: &'a str,
    script: Option<&'a str>,
    region: Option<&'a str>,
    variants: Vec<&'a str>,
}

impl<'a> LocaleFields<'a> {
    fn of(base: &'a str) -> Self {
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

/// The getters that read one extension keyword, with the keyword each reads.
const KEYWORD_GETTERS: &[(Native, &str)] = &[
    (Native::IntlLocaleCalendarGetter, "ca"),
    (Native::IntlLocaleCollationGetter, "co"),
    (Native::IntlLocaleHourCycleGetter, "hc"),
    (Native::IntlLocaleFirstDayOfWeekGetter, "fw"),
    (Native::IntlLocaleNumberingSystemGetter, "nu"),
];

/// The getters that answer with a subtag string, or `undefined` when the tag lacks it.
fn locale_text_property(native: Native, locale: &str, fields: &LocaleFields) -> Option<String> {
    if let Some((_, key)) = KEYWORD_GETTERS.iter().find(|(getter, _)| *getter == native) {
        return unicode_locale_keyword(locale, key);
    }
    match native {
        Native::IntlLocaleBaseNameGetter => Some(locale_base_name(locale)),
        Native::IntlLocaleLanguageGetter => Some(fields.language.to_owned()),
        Native::IntlLocaleScriptGetter => fields.script.map(str::to_owned),
        Native::IntlLocaleRegionGetter => fields.region.map(str::to_owned),
        Native::IntlLocaleVariantsGetter => {
            (!fields.variants.is_empty()).then(|| fields.variants.join("-"))
        }
        Native::IntlLocaleCaseFirstGetter => unicode_locale_keyword(locale, "kf").map(|value| {
            if value == "true" {
                String::new()
            } else {
                value
            }
        }),
        _ => None,
    }
}

/// The list getters, each with the keyword it reads and the value used when the tag has none.
fn locale_list_keyword(native: Native) -> Option<(&'static str, &'static str)> {
    match native {
        Native::IntlLocaleGetCalendars => Some(("ca", "gregory")),
        Native::IntlLocaleGetCollations => Some(("co", "default")),
        Native::IntlLocaleGetHourCycles => Some(("hc", "h12")),
        Native::IntlLocaleGetNumberingSystems => Some(("nu", "latn")),
        _ => None,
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

    pub(crate) fn intl_locale_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        let locale = self
            .hidden_string(this, INTL_LOCALE_SLOT)
            .ok_or_else(|| self.type_error(p, "incompatible Intl.Locale receiver".into()))?;
        let base = locale_base_name(&locale);
        let fields = LocaleFields::of(&base);
        match native {
            Native::IntlLocaleNumericGetter => Ok(
                if unicode_locale_keyword(&locale, "kn").is_some_and(|value| value != "false") {
                    Value::TRUE
                } else {
                    Value::FALSE
                },
            ),
            Native::IntlLocaleToString => Ok(self.allocate_string(locale.into())),
            Native::IntlLocaleMaximize => self.locale_in_current_realm(maximize_locale(&locale)),
            Native::IntlLocaleMinimize => self.locale_in_current_realm(minimize_locale(&locale)),
            Native::IntlLocaleGetTimeZones => self.locale_time_zones(fields.region),
            Native::IntlLocaleGetTextInfo => self.locale_text_info(fields.language),
            Native::IntlLocaleGetWeekInfo => self.locale_week_info(p, &locale, fields.region),
            _ => self.locale_string_getter(native, &locale, &fields),
        }
    }

    fn locale_string_getter(
        &mut self,
        native: Native,
        locale: &str,
        fields: &LocaleFields,
    ) -> Result<Value, JsError> {
        if let Some((key, default)) = locale_list_keyword(native) {
            let value = unicode_locale_keyword(locale, key).unwrap_or_else(|| default.into());
            return Ok(self.string_array(vec![value]));
        }
        Ok(match locale_text_property(native, locale, fields) {
            Some(text) => self.allocate_string(text.into()),
            None => Value::UNDEFINED,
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

    pub(crate) fn intl_namespace_construct(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        if native != Native::IntlLocale {
            return Err(self.type_error(
                p,
                quench_runtime::vm::call_printer::NOT_CONSTRUCTOR_MESSAGE.into(),
            ));
        }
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
