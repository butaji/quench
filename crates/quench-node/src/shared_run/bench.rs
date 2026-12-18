//! The benchmark CLI's argument checks, before the entry is resolved: its options are validated
//! here, and benchmark files are only checked for the patterns the options name.

use super::*;
use std::path::{Component, Path, PathBuf};

/// The benchmark options that take their value as the next argument.
const BENCH_VALUE_OPTIONS: [&str; 6] = [
    "--bench-isolation",
    "--bench-name-pattern",
    "--bench-reporter",
    "--bench-reporter-destination",
    "--bench-samples",
    "--bench-warmup",
];
/// The arguments an option with a value takes: the option and its value.
const OPTION_WITH_VALUE_ARGUMENTS: usize = 2;
/// The options that conflict with `--bench`, each with the mode it names.
const BENCH_CONFLICTS: [(&str, &str); 9] = [
    ("--eval", "--eval"),
    ("-e", "--eval"),
    ("--interactive", "--interactive"),
    ("-i", "--interactive"),
    ("--watch", "--watch"),
    ("--watch-path", "--watch"),
    ("--check", "--check"),
    ("-c", "--check"),
    ("--test", "--test"),
];

/// Validate the benchmark CLI's early argument errors before normal entry
/// resolution. This keeps invalid options from being reported as missing
/// benchmark files, while leaving benchmark execution to its own coordinator.
pub(super) fn validate_bench_cli_args(args: &[String]) -> Option<ExitCode> {
    if !args.iter().any(|arg| arg.starts_with("--bench") || arg == "--experimental-bench") {
        return None;
    }
    validate_bench_cli_args_slow(args)
}

#[cold]
#[inline(never)]
fn validate_bench_cli_args_slow(args: &[String]) -> Option<ExitCode> {
    let has_bench = args.iter().any(|arg| arg == "--bench");
    let has_bench_option = args.iter().any(|arg| {
        BENCH_VALUE_OPTIONS
            .iter()
            .any(|name| arg == name || arg.starts_with(&format!("{name}=")))
    });
    let experimental = args.iter().any(|arg| arg == "--experimental-bench");
    if (has_bench || has_bench_option) && !experimental {
        return Some(cli_usage_error("--experimental-bench is required"));
    }
    // Validate benchmark option values before entry resolution even when the
    // caller omitted --bench. This preserves the CLI's specific usage error
    // instead of falling through to a missing entry file.
    if let Some(status) = bench_option_error(args) {
        return Some(status);
    }
    if !has_bench {
        return None;
    }
    let patterns = bench_patterns(args);
    if let Some(status) = bench_conflict_error(args) {
        return Some(status);
    }
    bench_patterns_error(&patterns)
}

/// The benchmark option values that are checked, each with its check: the usage error for an
/// invalid value, or `None` for a valid one. The first failing row is the reported error.
const BENCH_VALUE_CHECKS: [(&str, fn(&str) -> Option<ExitCode>); 4] = [
    ("--bench-isolation", |value| {
        (!matches!(value, "process" | "none"))
            .then(|| cli_usage_error("invalid value for --bench-isolation"))
    }),
    ("--bench-samples", |value| match value.parse::<u32>() {
        Ok(0) | Err(_) => {
            let status = cli_usage_error("invalid value for --bench-samples");
            eprintln!(
                "{}: --bench-samples must be greater than 0",
                cli_executable_name()
            );
            Some(status)
        }
        Ok(_) => None,
    }),
    ("--bench-warmup", |value| match value.parse::<u64>() {
        Err(_) => Some(cli_usage_error("invalid value for --bench-warmup")),
        Ok(value) if value > u32::MAX as u64 => {
            Some(cli_usage_error("--bench-warmup is out of range"))
        }
        Ok(_) => None,
    }),
    ("--bench-name-pattern", |value| {
        regex::Regex::new(value)
            .is_err()
            .then(|| cli_usage_error("invalid regular expression for --bench-name-pattern"))
    }),
];

/// The first error in the benchmark option values `args` give.
fn bench_option_error(args: &[String]) -> Option<ExitCode> {
    BENCH_VALUE_CHECKS
        .iter()
        .find_map(|(option, check)| check(cli_option_value(args, option)?))
}

/// The file and glob patterns after `--bench`: the arguments that are neither options nor their
/// values, and every argument after `--`.
fn bench_patterns(args: &[String]) -> Vec<&String> {
    let bench_index = args.iter().position(|arg| arg == "--bench").unwrap_or(0);
    let mut patterns = Vec::new();
    let mut index = bench_index + 1;
    while index < args.len() {
        let argument = &args[index];
        if argument == "--" {
            patterns.extend(args[index + 1..].iter());
            break;
        }
        if BENCH_VALUE_OPTIONS.iter().any(|option| argument == option) {
            index += OPTION_WITH_VALUE_ARGUMENTS;
            continue;
        }
        if !argument.starts_with('-') {
            patterns.push(argument);
        }
        index += 1;
    }
    patterns
}

/// The error for a mode option given alongside `--bench`, the first one in `BENCH_CONFLICTS`.
fn bench_conflict_error(args: &[String]) -> Option<ExitCode> {
    for (conflict, label) in BENCH_CONFLICTS {
        if args
            .iter()
            .any(|arg| arg == conflict || arg.starts_with(&format!("{conflict}=")))
        {
            return Some(cli_usage_error(&format!(
                "either --bench or {label} can be used, not both"
            )));
        }
    }
    None
}

/// The error for `--bench` patterns that name no file, or no file of the child's single one.
fn bench_patterns_error(patterns: &[&String]) -> Option<ExitCode> {
    if patterns.is_empty() {
        eprintln!("--bench requires at least one file or glob pattern");
        return Some(ExitCode::FAILURE);
    }
    if std::env::var_os("NODE_BENCH_CONTEXT").as_deref() == Some(std::ffi::OsStr::new("child"))
        && patterns.len() != 1
    {
        eprintln!("benchmark child process requires exactly one file");
        return Some(ExitCode::FAILURE);
    }
    let cwd = std::env::current_dir().ok();
    if !patterns
        .iter()
        .any(|pattern| bench_pattern_has_file(pattern, cwd.as_deref()))
    {
        let patterns = patterns
            .iter()
            .map(|pattern| pattern.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        eprintln!("Could not find '{patterns}'");
        return Some(ExitCode::FAILURE);
    }
    None
}

fn bench_pattern_has_file(pattern: &str, cwd: Option<&Path>) -> bool {
    let path = Path::new(pattern);
    if !pattern
        .chars()
        .any(|character| matches!(character, '*' | '?' | '[' | '{'))
    {
        return path.is_file();
    }

    // Expand the common glob operators one path segment at a time. This
    // validation only chooses Node's early "Could not find" diagnostic; the
    // benchmark runner remains responsible for executing matching files.
    let Some(mut candidates) = glob_roots(path, cwd) else {
        return true;
    };
    for component in path.components() {
        candidates = match expand_component(candidates, component) {
            Ok(next) => next,
            Err(answer) => return answer,
        };
    }
    candidates.iter().any(|candidate| candidate.is_file())
}

/// Where a pattern's expansion starts: the root for an absolute pattern, else the working
/// directory. `None` when a relative pattern has no working directory to start from.
fn glob_roots(path: &Path, cwd: Option<&Path>) -> Option<Vec<PathBuf>> {
    if path.is_absolute() {
        Some(vec![PathBuf::from(std::path::MAIN_SEPARATOR.to_string())])
    } else {
        cwd.map(|cwd| vec![cwd.to_path_buf()])
    }
}

/// Expands `candidates` by one component of a pattern. `Err` carries the answer when the
/// component decides it.
fn expand_component(
    candidates: Vec<PathBuf>,
    component: Component<'_>,
) -> Result<Vec<PathBuf>, bool> {
    match component {
        Component::Normal(segment) => expand_segment(candidates, &segment.to_string_lossy()),
        Component::ParentDir => {
            let mut candidates = candidates;
            for candidate in &mut candidates {
                candidate.push("..");
            }
            Ok(candidates)
        }
        _ => Ok(candidates),
    }
}

/// Expands `candidates` by one segment of a pattern: a literal segment keeps the candidates that
/// exist, a glob segment the entries that match it.
fn expand_segment(candidates: Vec<PathBuf>, segment: &str) -> Result<Vec<PathBuf>, bool> {
    if segment.contains('{') || segment.contains('}') {
        // Brace expansion is uncommon for the benchmark CLI; defer it to
        // the regular entry resolver rather than rejecting a valid glob.
        return Err(true);
    }
    if !segment
        .chars()
        .any(|character| matches!(character, '*' | '?' | '['))
    {
        let mut candidates = candidates;
        candidates.retain_mut(|candidate| {
            candidate.push(segment);
            candidate.exists()
        });
        return Ok(candidates);
    }
    let Some(matcher) = bench_glob_segment_regex(segment) else {
        return Err(true);
    };
    let next = expand_matching(candidates, &matcher);
    if next.is_empty() {
        return Err(false);
    }
    Ok(next)
}

/// The entries of each candidate directory whose names `matcher` matches.
fn expand_matching(candidates: Vec<PathBuf>, matcher: &regex::Regex) -> Vec<PathBuf> {
    let mut next = Vec::new();
    for candidate in candidates {
        let Ok(entries) = std::fs::read_dir(candidate) else {
            continue;
        };
        for entry in entries.flatten() {
            if matcher.is_match(&entry.file_name().to_string_lossy()) {
                next.push(entry.path());
            }
        }
    }
    next
}

fn bench_glob_segment_regex(pattern: &str) -> Option<regex::Regex> {
    let mut source = String::from("^");
    let mut characters = pattern.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '*' => source.push_str(".*"),
            '?' => source.push('.'),
            '[' => {
                let mut class = String::from("[");
                let mut closed = false;
                for next in characters.by_ref() {
                    class.push(next);
                    if next == ']' {
                        closed = true;
                        break;
                    }
                }
                if closed {
                    source.push_str(&class);
                } else {
                    source.push_str("\\[");
                }
            }
            '\\' => source.push_str("\\\\"),
            value if ".+()|^$\\{}".contains(value) => {
                source.push('\\');
                source.push(value);
            }
            value => source.push(value),
        }
    }
    source.push('$');
    regex::Regex::new(&source).ok()
}
