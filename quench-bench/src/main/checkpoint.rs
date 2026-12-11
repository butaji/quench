use crate::*;

pub(crate) fn read_checkpoint(path: &Path) -> SuiteRecord {
    let bytes = fs::read(path).unwrap_or_else(|error| {
        fail(&format!(
            "cannot read checkpoint {}: {error}",
            path.display()
        ))
    });
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| fail(&format!("invalid checkpoint {}: {error}", path.display())))
}

pub(crate) fn write_checkpoint(path: &Path, report: &SuiteRecord) {
    let bytes = serde_json::to_vec_pretty(report).expect("serialize benchmark checkpoint");
    let mut temporary_name = path.as_os_str().to_os_string();
    temporary_name.push(format!(".tmp-{}-{}", std::process::id(), now_ns()));
    let temporary = PathBuf::from(temporary_name);
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        fail(&format!(
            "cannot write checkpoint {}: {error}",
            path.display()
        ));
    }
}

pub(crate) fn write_new_report(path: &Path, bytes: &[u8]) {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap_or_else(|error| fail(&format!("cannot create {}: {error}", path.display())));
    file.write_all(bytes).expect("write benchmark report");
}

pub(crate) fn validate_resume(saved: &SuiteRecord, expected: &SuiteRecord, files: &[PathBuf]) {
    if !resume_metadata_matches(saved, expected) {
        fail(
            "checkpoint provenance does not match this source, host, corpus, engines, rounds, or timeout",
        );
    }
    if saved.source_dirty {
        fail("cannot resume a checkpoint recorded from a dirty source tree");
    }
    let allowed = files
        .iter()
        .map(|file| file.display().to_string())
        .collect::<BTreeSet<_>>();
    if saved.fixtures.keys().any(|key| !allowed.contains(key)) {
        fail("checkpoint contains fixtures outside the selected fixture set");
    }
    for (key, fixture) in &saved.fixtures {
        let file = files
            .iter()
            .find(|file| file.display().to_string() == *key)
            .expect("fixture key validated above");
        if !same_json(&fixture.source, &fixture_artifact(expected.suite, file)) {
            fail(&format!("checkpoint fixture input changed: {key}"));
        }
        if fixture.valid && fixture.output_equal && !completed_rounds_valid(saved, fixture) {
            fail(&format!(
                "checkpoint claims invalid completed rounds for {key}"
            ));
        }
    }
}

fn completed_rounds_valid(saved: &SuiteRecord, fixture: &FixtureRecord) -> bool {
    let engine_names = saved
        .engines
        .iter()
        .map(|engine| engine.name.as_str())
        .collect::<Vec<_>>();
    fixture.rounds.len() == saved.rounds_requested
        && fixture
            .rounds
            .iter()
            .enumerate()
            .all(|(index, round)| round_is_valid(round, index, &engine_names))
}

fn round_is_valid(round: &RoundRecord, index: usize, engine_names: &[&str]) -> bool {
    let expected_order = (0..engine_names.len())
        .map(|offset| engine_names[(offset + index) % engine_names.len()])
        .collect::<Vec<_>>();
    round.round == index
        && round
            .execution_order
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            == expected_order
        && round.samples.len() == engine_names.len()
        && engine_names
            .iter()
            .all(|name| round.samples.get(*name).is_some_and(Sample::valid))
}

pub(crate) fn resume_metadata_matches(saved: &SuiteRecord, expected: &SuiteRecord) -> bool {
    same_run_configuration(saved, expected)
        && same_provenance(saved, expected)
        && saved.selected_fixtures == expected.selected_fixtures
}

fn same_run_configuration(saved: &SuiteRecord, expected: &SuiteRecord) -> bool {
    saved.schema == expected.schema
        && saved.suite == expected.suite
        && saved.jit_mode == expected.jit_mode
        && same_jit_configuration(saved, expected)
        && saved.rounds_requested == expected.rounds_requested
        && saved.timeout_ms == expected.timeout_ms
}

fn same_jit_configuration(saved: &SuiteRecord, expected: &SuiteRecord) -> bool {
    saved.jit_diagnostics == expected.jit_diagnostics
        && saved.jit_wasm_root == expected.jit_wasm_root
        && saved.jit_wasm_root_only == expected.jit_wasm_root_only
        && saved.jit_wasm_root_first == expected.jit_wasm_root_first
        && saved.jit_wasm_selective == expected.jit_wasm_selective
        && saved.jit_wasm_selective_ab == expected.jit_wasm_selective_ab
}

fn same_provenance(saved: &SuiteRecord, expected: &SuiteRecord) -> bool {
    saved.source_revision == expected.source_revision
        && saved.source_dirty == expected.source_dirty
        && same_json(&saved.corpus, &expected.corpus)
        && same_json(&saved.host, &expected.host)
        && same_json(&saved.engines, &expected.engines)
        && same_json(&saved.suite_inputs, &expected.suite_inputs)
}

pub(crate) fn same_json<T: Serialize>(left: &T, right: &T) -> bool {
    serde_json::to_value(left).ok() == serde_json::to_value(right).ok()
}
