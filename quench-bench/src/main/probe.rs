use crate::*;

pub(crate) fn measurement_environment(
    overrides: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    measurement_environment_from(|key| env::var(key).ok(), overrides)
}

/// The child environment built from `lookup` over `MEASUREMENT_ENV`, then `overrides`.
pub(crate) fn measurement_environment_from(
    lookup: impl Fn(&str) -> Option<String>,
    overrides: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    MEASUREMENT_ENV
        .iter()
        .filter_map(|key| lookup(key).map(|value| ((*key).to_string(), value)))
        .chain(overrides)
        .collect()
}

pub(crate) fn is_release_build(executable: &Path) -> bool {
    executable
        .components()
        .any(|component| component.as_os_str() == RELEASE_DIRECTORY)
}

/// Records each engine's binary and version, and warns when the quench under test is not a release build.
pub(crate) fn print_run_header(quench: &Path, engines: &[EngineRecord]) {
    for engine in engines {
        eprintln!(
            "engine {}: {} | {}",
            engine.name, engine.executable, engine.version
        );
    }
    if is_release_build(quench) {
        eprintln!("quench under test: {} (release build)", quench.display());
    } else {
        eprintln!("{NON_RELEASE_WARNING}: {}", quench.display());
    }
}

pub(crate) fn resolve_executable(path: &Path) -> Result<PathBuf, String> {
    if path.components().count() > 1 {
        return path
            .canonicalize()
            .map_err(|error| format!("cannot resolve {}: {error}", path.display()));
    }
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(path))
        .find(|candidate| candidate.is_file())
        .and_then(|candidate| candidate.canonicalize().ok())
        .ok_or_else(|| format!("executable not found: {}", path.display()))
}

pub(crate) fn version(executable: &Path, args: &[&str], envs: &BTreeMap<String, String>) -> String {
    let output = capture(executable, args, envs);
    let transcript = format!("{}\n{}", output.stdout, output.stderr);
    let quickjs_version = transcript
        .lines()
        .find(|line| line.contains("QuickJS version"));
    if output.timed_out || (output.status != 0 && quickjs_version.is_none()) {
        fail(&format!(
            "version probe failed for {}",
            executable.display()
        ));
    }
    transcript
        .lines()
        .find(|line| line.contains("QuickJS version"))
        .or_else(|| transcript.lines().find(|line| !line.trim().is_empty()))
        .unwrap_or("version unavailable")
        .trim()
        .to_string()
}

pub(crate) fn require_proof(name: &str, output: &Capture, expected: &str) -> String {
    let transcript = format!("{}\n{}", output.stdout, output.stderr);
    if output.status != 0 || output.timed_out || !transcript.contains(expected) {
        fail(&format!("JIT-off proof failed for {name}: {transcript}"));
    }
    format!(
        "command succeeded and reported {expected:?}: {}",
        transcript.trim()
    )
}

pub(crate) struct Capture {
    pub(crate) status: i32,
    pub(crate) timed_out: bool,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

pub(crate) fn capture(
    executable: &Path,
    args: &[&str],
    envs: &BTreeMap<String, String>,
) -> Capture {
    let output = Command::new(executable)
        .args(args)
        .env_clear()
        .envs(envs)
        .output();
    capture_output(output)
}

pub(crate) fn capture_output(output: std::io::Result<Output>) -> Capture {
    match output {
        Ok(output) => Capture {
            status: output.status.code().unwrap_or(-1),
            timed_out: false,
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        },
        Err(error) => Capture {
            status: -1,
            timed_out: false,
            stdout: String::new(),
            stderr: error.to_string(),
        },
    }
}

#[derive(serde::Deserialize)]
struct CombinedCli {
    arguments: Vec<String>,
    expected: String,
    guests: Vec<Guest>,
}

#[derive(serde::Deserialize)]
struct Guest {
    source: String,
    export: Option<String>,
}

fn combined_cli() -> CombinedCli {
    serde_json::from_str(include_str!(
        "../../../tools/layout-corpus/combined-cli.json"
    ))
    .expect("combined CLI fixtures")
}

/// Quench is the first engine in every suite. Probe its actual tier outside timed runs.
pub(crate) fn require_combined_cli(engine: &EngineSpec) {
    if engine.executable.file_name() != Some("quench".as_ref()) {
        fail("expected the unified quench CLI");
    }
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/layout-corpus");
    let probe = combined_cli();
    for guest in probe.guests {
        let path = corpus.join(&guest.source);
        let export = guest.export.map(|name| format!("--invoke={name}"));
        let mut args = engine.argv.iter().map(String::as_str).collect::<Vec<_>>();
        args.extend(export.as_deref());
        args.push(path.to_str().expect("UTF-8 fixture path"));
        args.extend(probe.arguments.iter().map(String::as_str));
        let result = capture(&engine.executable, &args, &engine.env);
        if result.status != 0 || result.timed_out || result.stdout.trim() != probe.expected {
            fail(&format!(
                "combined quench CLI check failed for {}: {} {}",
                guest.source, result.stdout, result.stderr
            ));
        }
    }
}

#[test]
fn combined_cli_covers_three_direct_guest_entries() {
    let probe = combined_cli();
    let entries = probe
        .guests
        .iter()
        .map(|guest| {
            let ext = Path::new(&guest.source)
                .extension()
                .unwrap()
                .to_str()
                .unwrap();
            (ext, guest.export.as_deref())
        })
        .collect::<Vec<_>>();
    assert_eq!(entries, [("lua", None), ("js", None), ("wat", Some("run"))]);
}
