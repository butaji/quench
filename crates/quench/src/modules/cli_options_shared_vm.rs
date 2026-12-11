//! Native option queries project the same startup state used by feature gates.
use crate::host::shared_vm::marked_operation;
use crate::modules::cli_options::CliOptions;
use crate::modules::js::{functions, node_state};
use quench_runtime::{NativeContext, RootId, RootedError};
pub(crate) mod internal;
mod schema;
const CACHE_KEY: &str = "\0native:options";
pub(crate) fn binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    if let Some(root) = shared.borrow().apis.builtin_cache.get(CACHE_KEY).copied() {
        return Ok(root);
    }
    let module = context.object_rooted()?;
    functions(
        context,
        module,
        &[
            ("getCLIOptionsValues", marked_operation!("cliOptionsValues")),
            ("getCLIOptionsInfo", marked_operation!("cliOptionsInfo")),
            ("getOptionsAsFlags", marked_operation!("cliOptionsFlags")),
            (
                "getEmbedderOptions",
                marked_operation!("cliEmbedderOptions"),
            ),
            (
                "parseNodeOptionsEnvVar",
                marked_operation!("cliParseNodeOptions"),
            ),
        ],
    )?;
    let root = context.retain(module)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(CACHE_KEY.into(), root);
    Ok(module)
}
/// `getCLIOptionsInfo()`: `{ options, aliases }`, Maps from each option to its
/// `{ type, defaultIsTrue }` and from each alias to the options it stands for.
pub(crate) fn info(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (map, set) = context.with_startup_intrinsics(|context| {
        let global = context.global_root()?;
        let map = context.get_named_property_rooted(global, "Map")?;
        let prototype = context.get_named_property_rooted(map, "prototype")?;
        let set = context.get_named_property_rooted(prototype, "set")?;
        Ok((map, set))
    })?;
    let options = context.construct_rooted(map, map, &[])?;
    for (name, kind, default) in super::cli_options::option_types() {
        let entry = context.object_rooted()?;
        let kind = context.number(f64::from(kind as u8));
        context.assign_named_property_rooted(entry, "type", kind)?;
        let default = context.boolean(default);
        context.assign_named_property_rooted(entry, "defaultIsTrue", default)?;
        let name = context.string_rooted(name);
        context.call_rooted(set, options, &[name, entry])?;
    }
    let aliases = context.construct_rooted(map, map, &[])?;
    for (alias, name) in super::cli_options::OPTION_ALIASES {
        let alias = context.string_rooted(alias);
        let name = context.string_rooted(name);
        let names = context.array_rooted(&[name])?;
        context.call_rooted(set, aliases, &[alias, names])?;
    }
    let result = context.object_rooted()?;
    context.assign_named_property_rooted(result, "options", options)?;
    context.assign_named_property_rooted(result, "aliases", aliases)?;
    Ok(result)
}
/// Original arguments in startup precedence order, retained for permission policy.
pub(crate) fn option_flags(context: &mut NativeContext<'_>) -> Vec<String> {
    let exec_argv = node_state(context).borrow().exec_argv.clone();
    let mut flags = Vec::new();
    if let Ok(node_options) = std::env::var("NODE_OPTIONS") {
        if let Ok(arguments) = crate::modules::cli_options::parse_node_options(&node_options) {
            flags.extend(arguments);
        }
    }
    append_env_file_options(&exec_argv, &mut flags);
    append_config_file_options(&exec_argv, &mut flags);
    flags.extend(exec_argv);
    flags
}

pub(crate) fn flags(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let options = node_state(context).borrow().config.cli.clone();
    let values = options
        .flags()
        .map(|flag| context.string_rooted(&flag))
        .collect::<Vec<_>>();
    context.array_rooted(&values)
}

fn option_file_paths(arguments: &[String], option: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut index = 0;
    while index < arguments.len() {
        if let Some(path) = arguments[index].strip_prefix(&format!("{option}=")) {
            paths.push(path.to_owned());
        } else if arguments[index] == option {
            if let Some(path) = arguments.get(index + 1) {
                paths.push(path.clone());
                index += 1;
            }
        }
        index += 1;
    }
    paths
}

fn append_env_file_options(arguments: &[String], flags: &mut Vec<String>) {
    if std::env::var_os("NODE_OPTIONS").is_some() {
        return;
    }
    for path in option_file_paths(arguments, "--env-file") {
        let Ok(contents) = std::fs::read_to_string(path) else {
            continue;
        };
        let values = crate::modules::util_env::parse_env_file(&contents);
        if let Some(node_options) = values.get("NODE_OPTIONS") {
            if let Ok(arguments) = crate::modules::cli_options::parse_node_options(node_options) {
                flags.extend(arguments);
            }
        }
    }
}

fn append_config_file_options(arguments: &[String], flags: &mut Vec<String>) {
    for path in option_file_paths(arguments, "--config-file") {
        let Ok(contents) = std::fs::read_to_string(path) else {
            continue;
        };
        let Ok(config) = serde_json::from_str::<serde_json::Value>(&contents) else {
            continue;
        };
        let Some(config) = config.as_object() else {
            continue;
        };
        for options in config.values() {
            let Some(options) = options.as_object() else {
                continue;
            };
            for (name, value) in options {
                match value {
                    serde_json::Value::Bool(true) => flags.push(format!("--{name}")),
                    serde_json::Value::Bool(false) | serde_json::Value::Null => {}
                    serde_json::Value::Array(values) => {
                        for value in values {
                            if let Some(value) = config_value_as_string(value) {
                                flags.push(format!("--{name}={value}"));
                            }
                        }
                    }
                    value => {
                        if let Some(value) = config_value_as_string(value) {
                            flags.push(format!("--{name}={value}"));
                        }
                    }
                }
            }
        }
    }
}

fn config_value_as_string(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(value) => Some(value.clone()),
        serde_json::Value::Number(value) => Some(value.to_string()),
        serde_json::Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}
pub(crate) fn embedder_options(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    // Quench runs without Node's embedders, so all embedder-specific switches
    // are false. Node's startup modules still query this binding during
    // bootstrap, including the benchmark runner.
    let result = context.null_object_rooted()?;
    for name in [
        "shouldNotRegisterESMLoader",
        "noGlobalSearchPaths",
        "noBrowserGlobals",
        "hasEmbedderPreload",
    ] {
        let key = context.string_rooted(name);
        let value = context.boolean(false);
        context.define_data_property_rooted(result, key, value, true, true, true)?;
    }
    Ok(result)
}
pub(crate) fn values(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let options = node_state(context).borrow().config.cli.clone();
    let result = context.null_object_rooted()?;
    define_flags(context, result, &options)?;
    for (name, value) in options.strings() {
        let value = context.string_rooted(value);
        define_value(context, result, name, value)?;
    }
    for (name, value) in options.numbers() {
        let value = match value.parse::<f64>() {
            Ok(value) => context.number(value),
            Err(_) => context.string_rooted(value),
        };
        define_value(context, result, name, value)?;
    }
    let value = context.boolean(options.was_provided("--test-random-seed"));
    define_value(context, result, "[has_test_random_seed]", value)?;
    for (name, values) in options.repeated_values() {
        let values = values
            .iter()
            .map(|value| context.string_rooted(value))
            .collect::<Vec<_>>();
        let array = context.array_rooted(&values)?;
        define_value(context, result, name, array)?;
    }
    Ok(result)
}

/// Defines each boolean option under its name, and its `--no-` negation.
fn define_flags(
    context: &mut NativeContext<'_>,
    result: RootId,
    options: &CliOptions,
) -> Result<(), RootedError> {
    for (name, enabled) in options.values() {
        for (name, enabled) in [
            (name.to_owned(), enabled),
            (
                format!("--no-{}", name.strip_prefix("--").expect("long option")),
                !enabled,
            ),
        ] {
            let value = context.boolean(enabled);
            define_value(context, result, &name, value)?;
        }
    }
    Ok(())
}

fn define_value(
    context: &mut NativeContext<'_>,
    result: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = context.string_rooted(name);
    context.define_data_property_rooted(result, key, value, true, true, true)?;
    Ok(())
}

pub(crate) fn parse_environment(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let text = context.to_string(value)?;
    match super::cli_options::parse_node_options(&text) {
        Ok(arguments) => {
            let arguments = arguments
                .iter()
                .map(|arg| context.string_rooted(arg))
                .collect::<Vec<_>>();
            context.array_rooted(&arguments)
        }
        Err(message) => {
            let error = context.error_rooted(message)?;
            Err(context.throw(error))
        }
    }
}
