use std::{
    env,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use quench_runtime::ExecutionMode;

use crate::{HarnessCache, StageReport, Test262Runner, Test262RuntimeHost, TestMetadata, Verdict};

const DEFAULT_TEST262_ROOT: &str = "tests/test262";

/// The test262 checkout: `TEST262_DIR`, else `tests/test262` under the working directory.
pub fn test262_root() -> PathBuf {
    test262_root_or(|| PathBuf::from(DEFAULT_TEST262_ROOT))
}

/// The test262 checkout: `TEST262_DIR`, else whatever `fallback` names.
pub fn test262_root_or(fallback: impl FnOnce() -> PathBuf) -> PathBuf {
    env::var_os("TEST262_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(fallback)
}

pub(crate) fn count(report: &mut StageReport, outcome: Verdict) {
    if let Verdict::Fail { .. } = outcome {
        report.failed += 1;
    } else {
        report.passed += 1;
    }
}

pub fn cached_harness<'a>(
    metadata: &TestMetadata,
    cache: &'a mut HarnessCache,
) -> Result<Vec<&'a str>, String> {
    // Harness fidelity is absolute: load only exact declared sources.
    cache.sources(&names(metadata))
}

pub(crate) fn record(report: &mut StageReport, path: PathBuf, outcome: Verdict) {
    match outcome {
        Verdict::Pass => report.passed += 1,
        Verdict::Fail { reason } => {
            report.failed += 1;
            report.failures.push((path, reason));
        }
    }
}

pub(crate) fn harness<F>(metadata: &TestMetadata, load: &mut F) -> Result<Vec<String>, String>
where
    F: FnMut(&str) -> Result<String, String>,
{
    // Harness fidelity is absolute: compose only exact declared sources.
    names(metadata).into_iter().map(load).collect()
}

pub(crate) fn names(metadata: &TestMetadata) -> Vec<&str> {
    if metadata.is_raw {
        return Vec::new();
    }
    let mut names = vec!["assert.js", "sta.js"];
    if metadata.is_async {
        names.push("doneprintHandle.js");
    }
    names.extend(
        metadata
            .includes
            .iter()
            .map(String::as_str)
            .filter(|include| !matches!(*include, "assert.js" | "sta.js")),
    );
    names
}

pub fn negative(outcome: Verdict, metadata: &TestMetadata) -> Verdict {
    let Some(expected_type) = metadata.negative_type.as_deref() else {
        return outcome;
    };
    match outcome {
        Verdict::Pass => Verdict::Fail {
            reason: format!("expected {expected_type} but execution completed"),
        },
        Verdict::Fail { reason } if expected_failure(&reason, metadata, expected_type) => {
            Verdict::Pass
        }
        Verdict::Fail { reason } => Verdict::Fail {
            reason: format!("expected {expected_type}, got {reason}"),
        },
    }
}

fn expected_failure(reason: &str, metadata: &TestMetadata, expected_type: &str) -> bool {
    if reason.starts_with("quench resolution SyntaxError:") {
        return expected_type == "SyntaxError"
            && matches!(
                metadata.negative_phase.as_deref(),
                None | Some("resolution")
            );
    }
    let early = reason.strip_prefix("quench runtime SyntaxError:");
    let runtime = [
        "quench runtime: ",
        "quench runtime jobs: ",
        "quench runtime async: ",
    ]
    .iter()
    .find_map(|prefix| reason.strip_prefix(prefix));
    if early.is_some() {
        return expected_type == "SyntaxError"
            && matches!(
                metadata.negative_phase.as_deref(),
                None | Some("parse" | "early")
            );
    }
    if runtime.is_some() && matches!(metadata.negative_phase.as_deref(), Some("parse" | "early")) {
        return false;
    }
    let error = runtime.unwrap_or(reason).trim_start();
    error == expected_type
        || error
            .strip_prefix(expected_type)
            .is_some_and(|rest| rest.starts_with(':'))
}

pub fn outcome(result: Result<(), String>) -> Verdict {
    result.map_or_else(|reason| Verdict::Fail { reason }, |_| Verdict::Pass)
}

/// The exact strict-variant transformation, shared by source and linked execution.
pub fn script_source(source: &str, strict: bool) -> std::borrow::Cow<'_, str> {
    if strict {
        let prefix = if source.starts_with("#!") {
            source
                .char_indices()
                .find(|(_, ch)| oxc_syntax::line_terminator::is_line_terminator(*ch))
                .map_or(source.len(), |(index, ch)| index + ch.len_utf8())
        } else {
            0
        };
        std::borrow::Cow::Owned(format!(
            "{}\n\"use strict\";\n{}",
            &source[..prefix],
            &source[prefix..]
        ))
    } else {
        std::borrow::Cow::Borrowed(source)
    }
}

/// Runner threads: `TEST262_JOBS` when positive, else the host's available parallelism.
/// The runner and harness cache one case process runs with, in `mode`, with the dynamic-source
/// support it asks for.
pub fn case_runner(
    root: &Path,
    mode: ExecutionMode,
    dynamic_source: bool,
) -> Result<(Test262Runner<Test262RuntimeHost>, HarnessCache), String> {
    let host = Test262RuntimeHost::new(mode).with_native_support(
        dynamic_source.then_some(quench_runtime::NativeImageSupport::DynamicSource),
    )?;
    Ok((
        Test262Runner::new(host),
        HarnessCache::new(root.join("harness")),
    ))
}

/// Why `parallel_map` could not return one result per item.
pub enum PoolFailure {
    WorkerPanicked,
    ResultsPoisoned,
    /// The item at this index was never claimed, so it has no result.
    Omitted(usize),
}

/// `work` applied to every item on `jobs` threads that claim items in input order; the results
/// keep the input order.
pub fn parallel_map<T: Sync, R: Send>(
    items: &[T],
    jobs: usize,
    work: impl Fn(&T) -> R + Sync,
) -> Result<Vec<R>, PoolFailure> {
    let cursor = AtomicUsize::new(0);
    let slots = Mutex::new((0..items.len()).map(|_| None).collect::<Vec<Option<R>>>());
    let mut panicked = false;
    thread::scope(|scope| {
        let handles = (0..jobs)
            .map(|_| {
                scope.spawn(|| {
                    loop {
                        let index = cursor.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(index) else {
                            break;
                        };
                        let result = work(item);
                        slots.lock().expect("parallel results poisoned")[index] = Some(result);
                    }
                })
            })
            .collect::<Vec<_>>();
        panicked = handles.into_iter().any(|handle| handle.join().is_err());
    });
    if panicked {
        return Err(PoolFailure::WorkerPanicked);
    }
    slots
        .into_inner()
        .map_err(|_| PoolFailure::ResultsPoisoned)?
        .into_iter()
        .enumerate()
        .map(|(index, slot)| slot.ok_or(PoolFailure::Omitted(index)))
        .collect()
}

pub fn worker_jobs() -> usize {
    std::env::var("TEST262_JOBS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|jobs| *jobs > 0)
        .or_else(|| std::thread::available_parallelism().ok().map(usize::from))
        .unwrap_or(1)
}

/// The per-test timeout every runner requires in `TEST262_TEST_TIMEOUT_MS`.
pub fn required_timeout_ms() -> Result<u64, String> {
    std::env::var("TEST262_TEST_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|timeout_ms| *timeout_ms > 0)
        .ok_or_else(|| {
            "TEST262_TEST_TIMEOUT_MS must be set to a positive timeout in milliseconds".into()
        })
}

/// The files whose path below `base` contains any of `filters`; all of them when there are none.
pub fn select_files(
    files: Vec<PathBuf>,
    base: &std::path::Path,
    filters: &[String],
) -> Vec<PathBuf> {
    if filters.is_empty() {
        return files;
    }
    files
        .into_iter()
        .filter(|path| {
            let relative = path.strip_prefix(base).unwrap_or(path).to_string_lossy();
            filters.iter().any(|filter| relative.contains(filter))
        })
        .collect()
}

/// Test files a worker claims at once from the shared queue.
pub const WORK_BATCH: usize = 32;

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_phase_metadata() -> TestMetadata {
        TestMetadata::parse("/*---\nnegative:\n  phase: parse\n  type: SyntaxError\n---*/").unwrap()
    }

    #[test]
    fn parse_phase_accepts_only_early_syntax_errors() {
        let metadata = parse_phase_metadata();
        assert!(expected_failure(
            "quench runtime SyntaxError: invalid token",
            &metadata,
            "SyntaxError"
        ));
        assert!(!expected_failure(
            "quench runtime: SyntaxError: thrown at runtime",
            &metadata,
            "SyntaxError"
        ));
        assert!(!expected_failure(
            "backend failed at /SyntaxError/example.js",
            &metadata,
            "SyntaxError"
        ));
        assert!(!expected_failure(
            "quench runtime: TypeError: mentions SyntaxError",
            &metadata,
            "SyntaxError"
        ));
    }

    #[test]
    fn runtime_phase_accepts_only_thrown_errors() {
        let mut runtime = parse_phase_metadata();
        runtime.negative_phase = Some("runtime".into());
        assert!(expected_failure(
            "quench runtime: SyntaxError: thrown at runtime",
            &runtime,
            "SyntaxError"
        ));
        assert!(!expected_failure(
            "quench runtime SyntaxError: invalid token",
            &runtime,
            "SyntaxError"
        ));
        assert!(!expected_failure(
            "quench resolution SyntaxError: invalid dependency",
            &runtime,
            "SyntaxError"
        ));
    }

    #[test]
    fn resolution_phase_accepts_only_resolution_errors() {
        let mut resolution = parse_phase_metadata();
        resolution.negative_phase = Some("resolution".into());
        assert!(expected_failure(
            "quench resolution SyntaxError: invalid dependency",
            &resolution,
            "SyntaxError"
        ));
        resolution.negative_phase = Some("parse".into());
        assert!(!expected_failure(
            "quench resolution SyntaxError: invalid dependency",
            &resolution,
            "SyntaxError"
        ));
    }
}
