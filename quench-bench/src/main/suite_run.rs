use crate::*;

/// Runs every selected fixture of a suite (or resumes a checkpoint), then writes the report.
pub(crate) fn run_suite(
    options: &Options,
    engines: &[EngineSpec],
    engine_records: Vec<EngineRecord>,
    files: &[PathBuf],
    source_revision: String,
    source_dirty: bool,
) {
    let mut report = initial_report(
        options,
        engine_records,
        files,
        source_revision,
        source_dirty,
    );
    let checkpoint_path = start_checkpoint(options, &mut report, files);
    for file in files {
        measure_file(options, engines, &mut report, file, checkpoint_path);
    }
    let complete = all_fixtures_valid(&report);
    report.complete = complete;
    report.qualification_ready = qualification_ready(options, &report, files, complete);
    if let Some(path) = checkpoint_path {
        write_checkpoint(path, &report);
    }
    let bytes = serde_json::to_vec_pretty(&report).unwrap();
    if let Some(path) = &options.output {
        write_new_report(path, &bytes);
        println!("wrote {}", path.display());
    } else {
        println!("{}", String::from_utf8(bytes).unwrap());
    }
    if !complete {
        std::process::exit(1);
    }
}

fn initial_report(
    options: &Options,
    engine_records: Vec<EngineRecord>,
    files: &[PathBuf],
    source_revision: String,
    source_dirty: bool,
) -> SuiteRecord {
    let suite = options.suite;
    SuiteRecord {
        schema: SUITE_REPORT_SCHEMA,
        suite,
        jit_mode: options.jit_mode,
        jit_diagnostics: options.jit_diagnostics,
        jit_wasm_root: options.jit_wasm_root,
        jit_wasm_root_only: options.jit_wasm_root_only,
        jit_wasm_root_first: options.jit_wasm_root_first,
        jit_wasm_selective: options.jit_wasm_selective,
        jit_wasm_selective_ab: options.jit_wasm_selective_ab,
        created_unix_ns: now_ns(),
        rounds_requested: options.rounds,
        timeout_ms: options.timeout_ms,
        source_revision,
        source_dirty,
        corpus: corpus_record(suite, files),
        host: host_identity(),
        quench_release_build: is_release_build(&options.quench),
        engines: engine_records,
        suite_inputs: suite.inputs(),
        selected_fixtures: files
            .iter()
            .map(|file| file.display().to_string())
            .collect(),
        fixtures: BTreeMap::new(),
        complete: false,
        qualification_ready: false,
    }
}

/// Loads the checkpoint to resume, or writes a new one; returns the path to keep updating.
fn start_checkpoint<'a>(
    options: &'a Options,
    report: &mut SuiteRecord,
    files: &[PathBuf],
) -> Option<&'a PathBuf> {
    if let Some(path) = &options.resume {
        let saved = read_checkpoint(path);
        validate_resume(&saved, report, files);
        *report = saved;
        eprintln!(
            "resuming {} completed fixture records from {}",
            report.fixtures.len(),
            path.display()
        );
    } else if let Some(path) = &options.checkpoint {
        if path.exists() {
            fail(&format!(
                "checkpoint already exists: {} (use --resume)",
                path.display()
            ));
        }
        write_checkpoint(path, report);
    }
    options.resume.as_ref().or(options.checkpoint.as_ref())
}

fn report_fixture(file: &Path, fixture: &FixtureRecord, rounds: usize) {
    eprintln!(
        "{}: {} ({}/{} rounds)",
        file.display(),
        if fixture.valid { "valid" } else { "incomplete" },
        fixture
            .rounds
            .iter()
            .filter(|round| round.samples.values().all(Sample::valid))
            .count(),
        rounds
    );
}

fn is_resumable(report: &SuiteRecord, key: &str, rounds: usize) -> bool {
    report.fixtures.get(key).is_some_and(|fixture| {
        fixture.valid && fixture.output_equal && fixture.rounds.len() == rounds
    })
}

/// Measures one fixture unless a resumed checkpoint already holds a valid record for it.
fn measure_file(
    options: &Options,
    engines: &[EngineSpec],
    report: &mut SuiteRecord,
    file: &Path,
    checkpoint_path: Option<&PathBuf>,
) {
    let key = file.display().to_string();
    if is_resumable(report, &key, options.rounds) {
        eprintln!(
            "{}: resumed valid fixture ({} rounds)",
            file.display(),
            options.rounds
        );
        return;
    }
    let fixture = run_fixture(
        options.suite,
        file,
        engines,
        options.rounds,
        options.timeout_ms,
    );
    report_fixture(file, &fixture, options.rounds);
    report.fixtures.insert(key, fixture);
    if let Some(path) = checkpoint_path {
        write_checkpoint(path, report);
        eprintln!(
            "checkpointed {} fixtures to {}",
            report.fixtures.len(),
            path.display()
        );
    }
}

fn all_fixtures_valid(report: &SuiteRecord) -> bool {
    !report.fixtures.is_empty()
        && report
            .fixtures
            .values()
            .all(|fixture| fixture.valid && fixture.output_equal)
}

fn qualification_ready(
    options: &Options,
    report: &SuiteRecord,
    files: &[PathBuf],
    complete: bool,
) -> bool {
    complete
        && options.rounds >= MIN_QUALIFYING_ROUNDS
        && no_experiment_selected(options)
        && report
            .fixtures
            .values()
            .all(|fixture| fixture.source.sha256.as_deref().is_some_and(valid_sha256))
        && fixture_selection_is_valid(options.suite, files)
        && report.corpus.checkout_clean
        && report.corpus.pinned_revision == report.corpus.checkout_revision
        && !report.source_dirty
}

fn no_experiment_selected(options: &Options) -> bool {
    !options.jit_diagnostics
        && options.jit_wasm_root.is_none()
        && !options.jit_wasm_root_only
        && !options.jit_wasm_root_first
        && !options.jit_wasm_selective
        && !options.jit_wasm_selective_ab
}
