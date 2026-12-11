//! Shared dotenv parsing for util.parseEnv and process.loadEnvFile.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

fn trim(content: &str) -> &str {
    content.trim_matches([' ', '\t', '\n'])
}

/// Splits off the first line; `rest` is what follows its newline.
fn split_line(content: &str) -> (&str, &str) {
    let newline = content.find('\n').unwrap_or(content.len());
    (
        &content[..newline],
        content.get(newline + 1..).unwrap_or(""),
    )
}

/// A quoted value closed at `closing`; the rest follows the closing line untrimmed.
fn closed_quote(content: &str, quote: u8, closing: usize) -> (String, &str) {
    let value = &content[1..closing];
    let value = if quote == b'"' {
        value.replace("\\n", "\n")
    } else {
        value.to_owned()
    };
    let after_quote = &content[closing + 1..];
    let rest = after_quote
        .find('\n')
        .map_or("", |index| &after_quote[index + 1..]);
    (value, rest)
}

/// Parses the value that follows `=`, returning it with the input that follows.
fn parse_value(content: &str) -> (String, &str) {
    let quote = content.as_bytes()[0];
    if matches!(quote, b'\'' | b'"' | b'`') {
        if let Some(closing) = content[1..].find(quote as char).map(|index| index + 1) {
            return closed_quote(content, quote, closing);
        }
        let (line, rest) = split_line(content);
        return (line.to_owned(), trim(rest));
    }
    let (line, rest) = split_line(content);
    let value = line.split_once('#').map_or(line, |(value, _)| value);
    (trim(value).to_owned(), trim(rest))
}

pub(crate) fn parse_env_file(input: &str) -> BTreeMap<String, String> {
    let normalized = input.replace('\r', "");
    let mut content = trim(&normalized);
    let mut values = BTreeMap::new();
    while !content.is_empty() {
        if content.starts_with(['\n', '#']) {
            content = content.find('\n').map_or("", |index| &content[index + 1..]);
            continue;
        }
        let Some(separator) = content.find(['=', '\n']) else {
            break;
        };
        if content.as_bytes()[separator] == b'\n' {
            content = trim(&content[separator + 1..]);
            continue;
        }
        let mut key = trim(&content[..separator]);
        content = &content[separator + 1..];
        if content.is_empty() || content.starts_with('\n') {
            values.insert(key.to_owned(), String::new());
            continue;
        }
        content = trim(content);
        if key.is_empty() {
            continue;
        }
        if let Some(exported) = key.strip_prefix("export ") {
            key = trim(exported);
        }
        if content.is_empty() {
            values.insert(key.to_owned(), String::new());
            break;
        }
        let (value, rest) = parse_value(content);
        values.insert(key.to_owned(), value);
        content = rest;
    }
    values
}

/// Arguments spanned by `--env-file <path>`, which takes its path as the next argument.
const SEPARATED_PATH_WIDTH: usize = 2;

/// One `--env-file` option: the requested path, whether it may be absent, and
/// how many arguments it spans.
struct EnvFileOption<'a> {
    path: &'a str,
    optional: bool,
    width: usize,
}

/// Recognises the `--env-file` option at `index`; `Ok(None)` for other arguments.
fn env_file_option(options: &[String], index: usize) -> Result<Option<EnvFileOption<'_>>, String> {
    let argument = options[index].as_str();
    if let Some(path) = argument.strip_prefix("--env-file=") {
        return Ok(Some(EnvFileOption {
            path,
            optional: false,
            width: 1,
        }));
    }
    if let Some(path) = argument.strip_prefix("--env-file-if-exists=") {
        return Ok(Some(EnvFileOption {
            path,
            optional: true,
            width: 1,
        }));
    }
    if argument == "--env-file" || argument == "--env-file-if-exists" {
        let Some(path) = options.get(index + 1) else {
            return Err(format!("bad option: {argument}"));
        };
        return Ok(Some(EnvFileOption {
            path,
            optional: argument == "--env-file-if-exists",
            width: SEPARATED_PATH_WIDTH,
        }));
    }
    if argument.starts_with("--env-file-") {
        return Err(format!("bad option: {argument}"));
    }
    Ok(None)
}

fn startup_options(node_options: Option<&str>, arguments: &[String]) -> Vec<String> {
    let mut options = node_options
        .and_then(|value| crate::modules::cli_options::parse_node_options(value).ok())
        .unwrap_or_default();
    options.extend(arguments.iter().cloned());
    options
}

fn resolve_path(path: &str, cwd: &Path) -> PathBuf {
    let requested = Path::new(path);
    if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        cwd.join(requested)
    }
}

/// Apply variables from startup `--env-file` options before Node's process
/// surface is initialized. Existing host variables keep precedence, while
/// later files override values from earlier files.
pub(crate) fn load_startup_env_files(node_options: Option<&str>, arguments: &[String], cwd: &Path) {
    let options = startup_options(node_options, arguments);
    let mut loaded = BTreeMap::new();
    let mut index = 0;
    while index < options.len() {
        if options[index] == "--" {
            break;
        }
        index += match env_file_option(&options, index) {
            Ok(Some(option)) => {
                if let Ok(contents) = std::fs::read_to_string(resolve_path(option.path, cwd)) {
                    loaded.extend(parse_env_file(&contents));
                }
                option.width
            }
            _ => 1,
        };
    }
    set_uninherited_variables(loaded);
}

/// Sets each variable that the host environment does not already define.
fn set_uninherited_variables(loaded: BTreeMap<String, String>) {
    if loaded.is_empty() {
        return;
    }
    // Reading files does not mutate the environment. Snapshot inherited names only
    // when there are values to apply, before the first environment write.
    let inherited: std::collections::HashSet<String> = std::env::vars_os()
        .filter_map(|(key, _)| key.into_string().ok())
        .collect();
    for (key, value) in loaded {
        if inherited.contains(&key) {
            continue;
        }
        // SAFETY: startup happens synchronously before guest code observes
        // process.env or starts child processes.
        unsafe { std::env::set_var(key, value) };
    }
}

/// Reports an optional `--env-file` that is absent as a warning, and any other
/// unreadable or malformed one as an error.
fn check_env_file(
    option: EnvFileOption<'_>,
    cwd: &Path,
    warnings: &mut Vec<String>,
) -> Result<(), String> {
    if option.path.contains(',') {
        return Err(format!("bad option: --env-file={}", option.path));
    }
    let path = resolve_path(option.path, cwd);
    if let Err(error) = std::fs::read(&path) {
        if option.optional && error.kind() == std::io::ErrorKind::NotFound {
            warnings.push(format!(
                "Warning: optional env file '{}' was not found",
                path.display()
            ));
        } else {
            return Err(format!("env file '{}': {error}", path.display()));
        }
    }
    Ok(())
}

/// Validate startup dotenv options and return warnings for optional files
/// that do not exist. The caller owns CLI formatting and exit status.
pub(crate) fn validate_startup_env_files(
    node_options: Option<&str>,
    arguments: &[String],
    cwd: &Path,
) -> Result<Vec<String>, String> {
    let options = startup_options(node_options, arguments);
    let mut warnings = Vec::new();
    let mut index = 0;
    while index < options.len() {
        if options[index] == "--" {
            break;
        }
        match env_file_option(&options, index)? {
            Some(option) => {
                let width = option.width;
                check_env_file(option, cwd, &mut warnings)?;
                index += width;
            }
            None => index += 1,
        }
    }
    Ok(warnings)
}

#[cfg(unix)]
unsafe extern "C" {
    fn tzset();
}

/// Date observes a change of `TZ` to the environment, as in Node: the runtime and POSIX
/// local-time conversion each cache the zone.
pub(crate) fn env_changed(key: &str) {
    if key == "TZ" {
        quench_runtime::local_timezone_changed();
        #[cfg(unix)]
        // SAFETY: the shared VM serializes host environment reads and writes (`set_env`).
        unsafe {
            tzset()
        };
    }
}
