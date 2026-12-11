use crate::*;

pub(crate) fn selected_fixtures(options: &Options) -> Vec<PathBuf> {
    if let Some(fixtures) = &options.fixtures {
        return fixtures
            .iter()
            .map(|fixture| options.suite.fixture(fixture))
            .collect();
    }
    if options.all {
        return options.suite.fixtures();
    }
    vec![options.suite.fixture(options.fixture.as_deref().unwrap())]
}

pub(crate) fn run_fixture(
    suite: Suite,
    file: &Path,
    engines: &[EngineSpec],
    rounds: usize,
    timeout_ms: u64,
) -> FixtureRecord {
    let (mut engines, mut unsupported_engines) = split_supported(suite, file, engines);
    let materialized = suite.materialize(file);
    let mut results = Vec::with_capacity(rounds);
    for round in 0..rounds {
        let order = rotated_order(&engines, round);
        let samples = measure_round(
            suite,
            file,
            &materialized,
            &order,
            timeout_ms,
            &mut unsupported_engines,
        );
        engines.retain(|engine| !unsupported_engines.contains_key(engine.name));
        for recorded in &mut results {
            let recorded: &mut RoundRecord = recorded;
            recorded
                .samples
                .retain(|name, _| !unsupported_engines.contains_key(name));
        }
        results.push(RoundRecord {
            round,
            execution_order: order.iter().map(|engine| engine.name.to_string()).collect(),
            samples,
        });
        if !results.last().unwrap().samples.values().all(Sample::valid) {
            break;
        }
    }
    materialized.remove();
    fixture_record(suite, file, &engines, rounds, results, unsupported_engines)
}

fn fixture_record(
    suite: Suite,
    file: &Path,
    engines: &[EngineSpec],
    rounds: usize,
    results: Vec<RoundRecord>,
    unsupported_engines: BTreeMap<String, String>,
) -> FixtureRecord {
    let valid = results.len() == rounds
        && results
            .iter()
            .all(|round| round.samples.values().all(Sample::valid));
    let output_equal = outputs_equal(suite, &results, engines);
    let summaries = engines
        .iter()
        .map(|engine| (engine.name.to_string(), summary(&results, engine.name)))
        .collect();
    FixtureRecord {
        source: fixture_artifact(suite, file),
        valid,
        output_equal,
        summaries,
        unsupported_engines,
        rounds: results,
    }
}

/// Runs one round in `order`; an engine that cannot run the fixture is recorded in
/// `unsupported_engines` and leaves the round.
fn measure_round(
    suite: Suite,
    file: &Path,
    materialized: &Materialized,
    order: &[EngineSpec],
    timeout_ms: u64,
    unsupported_engines: &mut BTreeMap<String, String>,
) -> BTreeMap<String, Sample> {
    let mut samples = BTreeMap::new();
    for engine in order {
        let mut sample = run(engine, materialized.arguments_for(engine), timeout_ms);
        sample.score = suite.score(file, &sample.stdout);
        if !sample.valid() && suite.failure_is_unsupported(engine) {
            unsupported_engines.insert(engine.name.to_string(), unsupported_failure(&sample));
            continue;
        }
        samples.insert(engine.name.to_string(), sample);
    }
    samples
}

/// The engines that support `file` in `suite`, and the reasons, by engine name, that the others
/// do not.
pub(crate) fn split_supported(
    suite: Suite,
    file: &Path,
    engines: &[EngineSpec],
) -> (Vec<EngineSpec>, BTreeMap<String, String>) {
    let (supported, unsupported): (Vec<_>, Vec<_>) = engines
        .iter()
        .map(|engine| (engine, suite.unsupported_reason(file, engine)))
        .partition(|(_, reason)| reason.is_none());
    let unsupported_engines = unsupported
        .into_iter()
        .filter_map(|(engine, reason)| Some((engine.name.to_string(), reason?)))
        .collect::<BTreeMap<_, _>>();
    let engines = supported
        .into_iter()
        .map(|(engine, _)| engine.clone())
        .collect();
    (engines, unsupported_engines)
}

/// A suite's runnable sources and the arguments that run them, per engine.
pub(crate) struct Materialized {
    pub(crate) temporaries: Vec<PathBuf>,
    pub(crate) arguments: Vec<OsString>,
    /// QuickJS's own arguments, when the suite needs a QuickJS-specific prelude.
    pub(crate) quickjs_arguments: Option<Vec<OsString>>,
}

impl Materialized {
    pub(crate) fn arguments_for(&self, engine: &EngineSpec) -> &[OsString] {
        match (&self.quickjs_arguments, engine.name) {
            (Some(arguments), "quickjs") => arguments,
            _ => &self.arguments,
        }
    }

    pub(crate) fn remove(self) {
        for temporary in self.temporaries {
            let _ = fs::remove_file(temporary);
        }
    }
}

pub(crate) fn write_temporary(name: &str, contents: &[u8]) -> PathBuf {
    let path = temporary_path(name);
    fs::write(&path, contents).unwrap_or_else(|error| fail(&error.to_string()));
    path
}

/// The longest stderr tail an unsupported-engine reason keeps.
pub(crate) const UNSUPPORTED_STDERR_TAIL: usize = 240;

pub(crate) fn unsupported_failure(sample: &Sample) -> String {
    let stderr = sample.stderr.trim_end();
    let tail_start =
        stderr.floor_char_boundary(stderr.len().saturating_sub(UNSUPPORTED_STDERR_TAIL));
    format!(
        "the engine exited with status {} without a score{}: {}",
        sample.status,
        if sample.timed_out { " (timed out)" } else { "" },
        &stderr[tail_start..]
    )
}

pub(crate) fn rotated_order(engines: &[EngineSpec], round: usize) -> Vec<EngineSpec> {
    (0..engines.len())
        .map(|offset| engines[(offset + round) % engines.len()].clone())
        .collect()
}

pub(crate) fn outputs_equal(suite: Suite, rounds: &[RoundRecord], engines: &[EngineSpec]) -> bool {
    rounds.iter().all(|round| {
        let Some(first) = engines
            .first()
            .and_then(|engine| round.samples.get(engine.name))
        else {
            return false;
        };
        engines.iter().all(|engine| {
            round.samples.get(engine.name).is_some_and(|sample| {
                sample.status == first.status
                    && suite.semantic_output(&sample.stdout) == suite.semantic_output(&first.stdout)
            })
        })
    })
}

pub(crate) fn materialize(file: &Path) -> PathBuf {
    materialize_with_runner(file, RUNNER.as_bytes())
}

pub(crate) fn temporary_path(name: &str) -> PathBuf {
    Path::new("/tmp").join(format!("quench-{}-{}-{name}", std::process::id(), now_ns()))
}

/// Newlines that separate the base, the fixture and the runner in one materialized script.
const JOINING_NEWLINES: usize = 2;

pub(crate) fn materialize_with_runner(file: &Path, runner: &[u8]) -> PathBuf {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let path = temporary_path(&format!("v8-v7-{name}"));
    let base = fs::read(Path::new(SUITE_DIR).join("base.js"))
        .unwrap_or_else(|error| fail(&error.to_string()));
    let fixture = fs::read(file).unwrap_or_else(|error| fail(&error.to_string()));
    let mut source =
        Vec::with_capacity(base.len() + fixture.len() + runner.len() + JOINING_NEWLINES);
    source.extend_from_slice(&base);
    source.push(b'\n');
    source.extend_from_slice(&fixture);
    source.push(b'\n');
    source.extend_from_slice(runner);
    fs::write(&path, source).unwrap_or_else(|error| fail(&error.to_string()));
    path
}

pub(crate) fn v8_v7_score(stdout: &str) -> Option<f64> {
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("Score: "))
        .and_then(|value| value.parse().ok())
}

pub(crate) fn semantic_output(stdout: &str) -> String {
    stdout
        .lines()
        .filter(|line| {
            !line.starts_with("Score: ")
                && *line != "----"
                && !line.starts_with("__quenchBenchResult: ")
                && !line.starts_with("__quenchFixedWork:")
        })
        .collect::<Vec<_>>()
        .join("\n")
}
