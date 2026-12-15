//! Diagnostic reports (`process.report`, lib/internal/process/report.js over
//! src/node_report.cc): the native settings, the report object, and the report's settings
//! binding. The signal, the public API, the header, the document and the resource members
//! live in the child modules.
//!
//! A report is one document of plain objects (`document`): `getReport` returns it, and the
//! binding's `getReport` and `writeReport` serialize it.
use crate::modules::event_target_shared_vm::{Attr, Attrs, DataValue, Key, Member, install_members};
use crate::host::shared_vm::marked_operation;
use crate::modules::js::{
    Context, FOURTH_ARGUMENT, THIRD_ARGUMENT, arg, functions, node_state,
};
use quench_runtime::{RootId, RootedError, Value};

#[path = "report_configuration_shared_vm/api.rs"]
mod api;
#[path = "report_configuration_shared_vm/document.rs"]
mod document;
#[path = "report_configuration_shared_vm/header.rs"]
mod header;
#[path = "report_configuration_shared_vm/resources.rs"]
mod resources;
#[path = "report_configuration_shared_vm/signal.rs"]
mod signal;

pub(crate) use crate::modules::keys::{STDERR, STDOUT};
pub(crate) use api::{binding_get_report, get_report, write_report};
pub(crate) use resources::MICROS_PER_SECOND;
pub(crate) use signal::{initialize_signal, signal_report};

/// How a setting's value is stored and how its public setter validates it.
#[derive(Clone, Copy)]
enum Kind {
    /// A boolean; the public setter requires one.
    Boolean,
    /// The binding stores truthiness; the public setter requires a boolean.
    Truthiness,
    String,
    /// A signal name, which the public setter checks against the platform's signals.
    Signal,
}
struct Setting {
    /// The `process.report` accessor.
    property: &'static str,
    /// The name the public setter validates its value under.
    argument: &'static str,
    /// The `internalBinding('report')` getter and setter.
    get: &'static str,
    set: &'static str,
    option: &'static str,
    kind: Kind,
}
/// The settings, in `process.report`'s accessor order.
const SETTINGS: &[Setting] = &[
    Setting {
        property: "directory",
        argument: "directory",
        get: "getDirectory",
        set: "setDirectory",
        option: "--report-dir",
        kind: Kind::String,
    },
    Setting {
        property: "filename",
        argument: "filename",
        get: "getFilename",
        set: "setFilename",
        option: "--report-filename",
        kind: Kind::String,
    },
    Setting {
        property: "compact",
        argument: "compact",
        get: "getCompact",
        set: "setCompact",
        option: "--report-compact",
        kind: Kind::Truthiness,
    },
    Setting {
        property: "excludeNetwork",
        argument: "excludeNetwork",
        get: "getExcludeNetwork",
        set: "setExcludeNetwork",
        option: "--report-exclude-network",
        kind: Kind::Boolean,
    },
    Setting {
        property: "signal",
        argument: "signal",
        get: "getSignal",
        set: "setSignal",
        option: "--report-signal",
        kind: Kind::Signal,
    },
    Setting {
        property: "reportOnFatalError",
        argument: "trigger",
        get: "shouldReportOnFatalError",
        set: "setReportOnFatalError",
        option: "--report-on-fatalerror",
        kind: Kind::Boolean,
    },
    Setting {
        property: "reportOnSignal",
        argument: "trigger",
        get: "shouldReportOnSignal",
        set: "setReportOnSignal",
        option: "--report-on-signal",
        kind: Kind::Boolean,
    },
    Setting {
        property: "reportOnUncaughtException",
        argument: "trigger",
        get: "shouldReportOnUncaughtException",
        set: "setReportOnUncaughtException",
        option: "--report-uncaught-exception",
        kind: Kind::Boolean,
    },
    Setting {
        property: "excludeEnv",
        argument: "excludeEnv",
        get: "getExcludeEnv",
        set: "setExcludeEnv",
        option: "--report-exclude-env",
        kind: Kind::Boolean,
    },
];
#[derive(Clone)]
enum SettingValue {
    Boolean(bool),
    String(String),
}
pub(crate) struct State {
    values: Vec<SettingValue>,
    /// Reports written with a generated name, which counts them.
    sequence: u32,
}
impl Default for State {
    fn default() -> Self {
        Self::from_options(&super::cli_options::CliOptions::default())
    }
}
impl State {
    pub(crate) fn from_options(options: &super::cli_options::CliOptions) -> Self {
        Self {
            values: SETTINGS
                .iter()
                .map(|setting| match setting.kind {
                    Kind::Boolean | Kind::Truthiness => {
                        SettingValue::Boolean(options.enabled(setting.option))
                    }
                    Kind::String | Kind::Signal => SettingValue::String(
                        options
                            .string_value(setting.option)
                            .expect("declared report string option")
                            .to_owned(),
                    ),
                })
                .collect(),
            sequence: 0,
        }
    }
}

fn setting_position(property: &str) -> usize {
    SETTINGS
        .iter()
        .position(|setting| setting.property == property)
        .expect("declared report setting")
}
fn value(context: &mut Context<'_>, property: &str) -> SettingValue {
    node_state(context).borrow().config.report.values[setting_position(property)].clone()
}
fn flag(context: &mut Context<'_>, property: &str) -> bool {
    matches!(value(context, property), SettingValue::Boolean(true))
}
fn text(context: &mut Context<'_>, property: &str) -> String {
    match value(context, property) {
        SettingValue::String(text) => text,
        SettingValue::Boolean(_) => unreachable!("report setting {property} is a string"),
    }
}
fn store(context: &mut Context<'_>, index: usize, value: SettingValue) {
    node_state(context).borrow_mut().config.report.values[index] = value;
}

const DIRECTORY: &str = "directory";
const FILENAME: &str = "filename";
const COMPACT: &str = "compact";
const EXCLUDE_NETWORK: &str = "excludeNetwork";
const EXCLUDE_ENV: &str = "excludeEnv";
const REPORT_ON_SIGNAL: &str = "reportOnSignal";
const REPORT_ON_UNCAUGHT_EXCEPTION: &str = "reportOnUncaughtException";

/// `process.report`: an enumerable, configurable getter of the one report object.
pub(crate) fn install(context: &mut Context<'_>, process: RootId) -> Result<(), RootedError> {
    let getter =
        context.host_function_named(crate::host::shared_vm::operation!("processReport"), "get")?;
    accessor(context, process, "report", getter, None)
}

fn accessor(
    context: &mut Context<'_>,
    object: RootId,
    name: &str,
    get: RootId,
    set: Option<RootId>,
) -> Result<(), RootedError> {
    let set = match set {
        Some(set) => set,
        None => context.undefined(),
    };
    let key = context.string_rooted(name);
    install_members(
        context,
        object,
        &[Member::AccessorValues {
            key: Key::Rooted(key),
            get: Some(0),
            set: Some(1),
        }],
        Attrs::of(&[Attr::Enumerable, Attr::Configurable]),
        &[get, set],
    )
}

/// The `builtin_cache` key of the report object.
const REPORT: &str = "\0node/process/report";

fn cached(
    context: &mut Context<'_>,
    key: &str,
    build: fn(&mut Context<'_>) -> Result<RootId, RootedError>,
) -> Result<RootId, RootedError> {
    let state = node_state(context);
    if let Some(value) = state.borrow().apis.builtin_cache.get(key).copied() {
        return Ok(value);
    }
    let value = build(context)?;
    let value = context.retain(value)?;
    state
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(key.into(), value);
    Ok(value)
}

/// The `process.report` getter.
pub(crate) fn report(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    cached(context, REPORT, build_report)
}

fn build_report(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let report = context.object_rooted()?;
    functions(
        context,
        report,
        &[
            ("writeReport", marked_operation!("reportWrite")),
            ("getReport", marked_operation!("reportGet")),
        ],
    )?;
    for (index, setting) in SETTINGS.iter().enumerate() {
        let data = context.number(index as f64);
        let get = context.host_function_named_with_data(
            crate::host::shared_vm::operation!("reportConfigGet"),
            &format!("get {}", setting.property),
            data,
        )?;
        let set = context.host_function_named_with_data(
            crate::host::shared_vm::operation!("reportPropertySet"),
            &format!("set {}", setting.property),
            data,
        )?;
        accessor(context, report, setting.property, get, Some(set))?;
    }
    Ok(report)
}

pub(crate) fn binding(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(
        context,
        "\0binding:report",
        create_binding,
    )
}
fn create_binding(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let module = context.object_rooted()?;
    functions(
        context,
        module,
        &[
            ("writeReport", marked_operation!("reportBindingWrite")),
            ("getReport", marked_operation!("reportBindingGet")),
        ],
    )?;
    for (index, setting) in SETTINGS.iter().enumerate() {
        let data = context.number(index as f64);
        for (name, operation) in [
            (setting.get, marked_operation!("reportConfigGet")),
            (setting.set, marked_operation!("reportConfigSet")),
        ] {
            let function = context.host_function_named_with_data(operation.id(), name, data)?;
            let install_key = context.string_rooted(name);
            install_members(
                context,
                module,
                &[Member::Data(Key::Rooted(install_key), DataValue::Capture(0))],
                Attrs::ENUMERABLE,
                &[function],
            )?;
        }
    }
    Ok(module)
}

fn setting_index(context: &mut Context<'_>) -> Result<usize, RootedError> {
    let data = context.host_function_data()?;
    context
        .rooted_value(data)
        .and_then(Value::as_number)
        .map(|index| index as usize)
        .filter(|index| *index < SETTINGS.len())
        .ok_or_else(|| RootedError::host("report configuration capture is invalid"))
}

pub(crate) fn get(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let index = setting_index(context)?;
    Ok(
        match node_state(context).borrow().config.report.values[index].clone() {
            SettingValue::Boolean(value) => context.boolean(value),
            SettingValue::String(value) => context.string_rooted(&value),
        },
    )
}

/// The binding's setter: the value as its kind stores it.
pub(crate) fn set(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let index = setting_index(context)?;
    let value = arg(context, args, 0);
    let parsed = match SETTINGS[index].kind {
        Kind::Boolean => context
            .rooted_value(value)
            .and_then(Value::as_bool)
            .map(SettingValue::Boolean),
        Kind::Truthiness => Some(SettingValue::Boolean(context.truthy_rooted(value)?)),
        Kind::String | Kind::Signal => context.string_text(value)?.map(SettingValue::String),
    }
    .ok_or_else(|| RootedError::host("invalid native report setting value"))?;
    store(context, index, parsed);
    Ok(context.undefined())
}

/// A `process.report` setter: validates as lib/internal/process/report.js does, and
/// moves the report signal's listener when the signal or `reportOnSignal` changes.
pub(crate) fn set_property(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let index = setting_index(context)?;
    let setting = &SETTINGS[index];
    let value = arg(context, args, 0);
    let Some(parsed) = parse_setting_value(context, setting.kind, value)? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context,
            value,
            setting.argument,
            expected_type(setting.kind),
        )?);
    };
    apply_setting(context, index, parsed)?;
    Ok(context.undefined())
}

/// The value of `value` as a setting of `kind` stores it, or `None` when its type is wrong.
fn parse_setting_value(
    context: &mut Context<'_>,
    kind: Kind,
    value: RootId,
) -> Result<Option<SettingValue>, RootedError> {
    Ok(match kind {
        Kind::Boolean | Kind::Truthiness => context
            .rooted_value(value)
            .and_then(Value::as_bool)
            .map(SettingValue::Boolean),
        Kind::String | Kind::Signal => context.string_text(value)?.map(SettingValue::String),
    })
}

fn expected_type(kind: Kind) -> &'static str {
    match kind {
        Kind::Boolean | Kind::Truthiness => "boolean",
        Kind::String | Kind::Signal => "string",
    }
}

/// Stores a validated value; the signal and `reportOnSignal` settings also move the listener.
fn apply_setting(
    context: &mut Context<'_>,
    index: usize,
    parsed: SettingValue,
) -> Result<(), RootedError> {
    let setting = &SETTINGS[index];
    match (setting.kind, &parsed) {
        (Kind::Signal, SettingValue::String(name)) => {
            signal::validate_signal(context, name)?;
            signal::remove_signal_listener(context)?;
            signal::add_signal_listener(context, Some(name))?;
            store(context, index, parsed);
        }
        _ if setting.property == REPORT_ON_SIGNAL => {
            store(context, index, parsed);
            signal::remove_signal_listener(context)?;
            signal::add_signal_listener(context, None)?;
        }
        _ => store(context, index, parsed),
    }
    Ok(())
}

fn process(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))
}

fn string(
    context: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: &str,
) -> Result<(), RootedError> {
    let value = context.string_rooted(value);
    let install_key = context.string_rooted(name);
    install_members(
        context,
        object,
        &[Member::Data(Key::Rooted(install_key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )
}
fn number(
    context: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: f64,
) -> Result<(), RootedError> {
    let value = context.number(value);
    let install_key = context.string_rooted(name);
    install_members(
        context,
        object,
        &[Member::Data(Key::Rooted(install_key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )
}

pub(crate) fn report_on_uncaught_exception(context: &mut Context<'_>) -> bool {
    flag(context, REPORT_ON_UNCAUGHT_EXCEPTION)
}

pub(crate) fn set_report_on_uncaught_exception(context: &mut Context<'_>, enabled: bool) {
    store(
        context,
        setting_position(REPORT_ON_UNCAUGHT_EXCEPTION),
        SettingValue::Boolean(enabled),
    );
}

/// The binding's `writeReport(event, trigger, file, err)`.
pub(crate) fn binding_write_report(
    context: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let file = arg(context, args, THIRD_ARGUMENT);
    let error = arg(context, args, FOURTH_ARGUMENT);
    write_report(context, receiver, &[file, error])
}
