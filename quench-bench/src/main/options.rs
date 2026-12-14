use crate::*;

pub(crate) struct Options {
    pub(crate) suite: Suite,
    pub(crate) jit_mode: JitMode,
    pub(crate) jit_diagnostics: bool,
    pub(crate) jit_wasm_root: Option<u32>,
    pub(crate) jit_wasm_root_only: bool,
    pub(crate) jit_wasm_root_first: bool,
    pub(crate) jit_wasm_selective: bool,
    pub(crate) jit_wasm_selective_ab: bool,
    pub(crate) fixture: Option<String>,
    pub(crate) fixtures: Option<Vec<String>>,
    pub(crate) all: bool,
    pub(crate) preflight_only: bool,
    pub(crate) node: PathBuf,
    pub(crate) bun: PathBuf,
    pub(crate) qjs: PathBuf,
    pub(crate) quench: PathBuf,
    pub(crate) quench_peer: Option<PathBuf>,
    pub(crate) rounds: usize,
    pub(crate) fixed_work: bool,
    pub(crate) timeout_ms: u64,
    pub(crate) output: Option<PathBuf>,
    pub(crate) checkpoint: Option<PathBuf>,
    pub(crate) resume: Option<PathBuf>,
}

pub(crate) fn jit_wasm_root_only_error(
    suite: Suite,
    jit_mode: JitMode,
    root: Option<u32>,
    root_only: bool,
) -> Option<&'static str> {
    (root_only && (suite != Suite::JetStream3 || jit_mode != JitMode::Jit || root.is_none()))
        .then_some("--jit-wasm-root-only requires --suite jetstream3 --jit-wasm-root ID")
}

pub(crate) fn jit_wasm_root_first_error(
    suite: Suite,
    jit_mode: JitMode,
    root: Option<u32>,
    root_first: bool,
    root_only: bool,
) -> Option<&'static str> {
    (root_first
        && (suite != Suite::JetStream3
            || jit_mode != JitMode::Jit
            || root.is_none()
            || root_only))
        .then_some("--jit-wasm-root-first requires --suite jetstream3 --jit-wasm-root ID and cannot combine with --jit-wasm-root-only")
}

pub(crate) fn jit_wasm_selective_error(
    suite: Suite,
    jit_mode: JitMode,
    root: Option<u32>,
    root_only: bool,
    selective: bool,
) -> Option<&'static str> {
    (selective
        && (suite != Suite::JetStream3
            || jit_mode != JitMode::Jit
            || root.is_some()
            || root_only))
        .then_some("--jit-wasm-selective requires --suite jetstream3 and cannot combine with --jit-wasm-root, --jit-wasm-root-only, or --jit-wasm-root-first")
}

pub(crate) fn jit_wasm_selective_ab_error(options: &Options) -> Option<&'static str> {
    if !options.jit_wasm_selective_ab {
        return None;
    }
    if selective_ab_mode_conflicts(options) {
        return Some(
            "--jit-wasm-selective-ab requires --suite jetstream3, at least 3 rounds, and no other JIT diagnostic modes",
        );
    }
    if options.preflight_only {
        return (options.fixture.is_some() || options.fixtures.is_some() || options.all)
            .then_some("--preflight-only cannot select fixtures");
    }
    let pinned = SELECTIVE_HANDOFF_CONFIG.fixture_name;
    let one_pinned_fixture = options.fixture.as_deref() == Some(pinned)
        || options
            .fixtures
            .as_ref()
            .is_some_and(|fixtures| fixtures.len() == 1 && fixtures[0] == pinned);
    (!one_pinned_fixture || options.all).then_some(
        "--jit-wasm-selective-ab is pinned to the single JetStream fixture gcc-loops-wasm",
    )
}

fn selective_ab_mode_conflicts(options: &Options) -> bool {
    options.suite != Suite::JetStream3
        || options.jit_mode != JitMode::Jit
        || options.rounds < SELECTIVE_HANDOFF_CONFIG.minimum_rounds
        || options.jit_diagnostics
        || options.jit_wasm_root.is_some()
        || options.jit_wasm_root_only
        || options.jit_wasm_root_first
        || options.jit_wasm_selective
        || options.fixed_work
        || options.quench_peer.is_some()
}

pub(crate) fn parse_options() -> Options {
    parse_options_from(env::args().skip(1))
}

pub(crate) fn parse_options_from(args: impl IntoIterator<Item = String>) -> Options {
    let mut args = args.into_iter();
    let first = args
        .next()
        .unwrap_or_else(|| usage("missing fixture or --all"));
    let mut options = initial_options(&first);
    if first == "--fixtures" {
        let list = args
            .next()
            .unwrap_or_else(|| usage("--fixtures requires a comma-separated list"));
        options.fixtures = Some(parse_fixture_list(&list));
    } else if !options.all && !options.preflight_only {
        options.fixture = Some(first);
    }
    while let Some(arg) = args.next() {
        apply_flag(&mut options, &arg, &mut args);
    }
    check_options(&options);
    options
}

fn initial_options(first: &str) -> Options {
    Options {
        suite: Suite::V8V7,
        jit_mode: JitMode::Jit,
        jit_diagnostics: false,
        jit_wasm_root: None,
        jit_wasm_root_only: false,
        jit_wasm_root_first: false,
        jit_wasm_selective: false,
        jit_wasm_selective_ab: false,
        fixture: None,
        fixtures: None,
        all: first == "--all",
        preflight_only: first == "--preflight-only",
        node: "node".into(),
        bun: "bun".into(),
        qjs: "qjs".into(),
        quench: "target/experiment/quench".into(),
        quench_peer: None,
        rounds: MIN_QUALIFYING_ROUNDS,
        fixed_work: false,
        timeout_ms: DEFAULT_TIMEOUT_MS,
        output: None,
        checkpoint: None,
        resume: None,
    }
}

/// Applies one flag and its value, if any; an unknown flag is a usage error.
fn apply_flag(options: &mut Options, arg: &str, args: &mut impl Iterator<Item = String>) {
    let applied = apply_selection_flag(options, arg, args)
        || apply_jit_flag(options, arg, args)
        || apply_path_flag(options, arg, args)
        || apply_run_flag(options, arg, args);
    if !applied {
        usage(&format!("unknown argument: {arg}"));
    }
}

fn apply_selection_flag(
    options: &mut Options,
    arg: &str,
    args: &mut impl Iterator<Item = String>,
) -> bool {
    match arg {
        "--suite" => {
            let name = args
                .next()
                .unwrap_or_else(|| usage("missing value for --suite"));
            options.suite = Suite::parse(&name);
        }
        "--fixtures" => {
            if options.fixture.is_some() || options.fixtures.is_some() {
                usage("--fixtures cannot be combined with a positional fixture");
            }
            let list = args
                .next()
                .unwrap_or_else(|| usage("--fixtures requires a comma-separated list"));
            options.fixtures = Some(parse_fixture_list(&list));
        }
        _ => return false,
    }
    true
}

fn apply_jit_flag(
    options: &mut Options,
    arg: &str,
    args: &mut impl Iterator<Item = String>,
) -> bool {
    match arg {
        "--no-jit" => options.jit_mode = JitMode::NoJit,
        "--jit-diagnostics" => options.jit_diagnostics = true,
        "--jit-wasm-selective" => options.jit_wasm_selective = true,
        "--jit-wasm-selective-ab" => options.jit_wasm_selective_ab = true,
        "--jit-wasm-root-only" => options.jit_wasm_root_only = true,
        "--jit-wasm-root-first" => options.jit_wasm_root_first = true,
        "--jit-wasm-root" => {
            options.jit_wasm_root = Some(
                u32::try_from(required_number(args, "--jit-wasm-root"))
                    .unwrap_or_else(|_| usage("--jit-wasm-root is too large")),
            )
        }
        _ => return false,
    }
    true
}

fn apply_path_flag(
    options: &mut Options,
    arg: &str,
    args: &mut impl Iterator<Item = String>,
) -> bool {
    match arg {
        "--node" => options.node = required_path(args, "--node"),
        "--bun" => options.bun = required_path(args, "--bun"),
        "--qjs" => options.qjs = required_path(args, "--qjs"),
        "--quench" => options.quench = required_path(args, "--quench"),
        "--quench-peer" => options.quench_peer = Some(required_path(args, "--quench-peer")),
        "--out" => options.output = Some(required_path(args, "--out")),
        "--checkpoint" => options.checkpoint = Some(required_path(args, "--checkpoint")),
        "--resume" => options.resume = Some(required_path(args, "--resume")),
        _ => return false,
    }
    true
}

fn apply_run_flag(
    options: &mut Options,
    arg: &str,
    args: &mut impl Iterator<Item = String>,
) -> bool {
    match arg {
        "--fixed-work" => options.fixed_work = true,
        "--runs" => {
            options.rounds = usize::try_from(required_number(args, "--runs"))
                .unwrap_or_else(|_| usage("--runs is too large"));
            if options.rounds == 0 {
                usage("--runs must be positive");
            }
        }
        "--timeout-ms" => {
            options.timeout_ms = required_number(args, "--timeout-ms");
            if options.timeout_ms == 0 {
                usage("--timeout-ms must be positive");
            }
        }
        "--help" | "-h" => usage(""),
        _ => return false,
    }
    true
}

/// Rejects flag combinations that cannot run together, checking in a fixed order.
fn check_options(options: &Options) {
    check_preflight_fixtures(options);
    check_checkpoint_pairs(options);
    check_all_and_fixtures(options);
    check_preflight_checkpoints(options);
    check_fixed_work_suite(options);
    check_jit_options(options);
    check_fixed_work_and_output(options);
}

fn check_preflight_fixtures(options: &Options) {
    if options.preflight_only && (options.fixture.is_some() || options.fixtures.is_some()) {
        usage("--preflight-only does not take fixtures");
    }
}

fn check_checkpoint_pairs(options: &Options) {
    if options.checkpoint.is_some() && options.resume.is_some() {
        usage("--checkpoint and --resume are mutually exclusive");
    }
    if (options.checkpoint.is_some() || options.resume.is_some())
        && !options.all
        && options.fixtures.is_none()
    {
        usage("--checkpoint and --resume require --all or --fixtures");
    }
}

fn check_all_and_fixtures(options: &Options) {
    if options.all && options.fixtures.is_some() {
        usage("use --fixtures by itself; it already selects an explicit fixture set");
    }
    if options.fixtures.is_some() && options.suite != Suite::JetStream3 {
        usage("--fixtures is currently supported only with --suite jetstream3");
    }
}

fn check_preflight_checkpoints(options: &Options) {
    if options.preflight_only && (options.checkpoint.is_some() || options.resume.is_some()) {
        usage("--preflight-only cannot use checkpoints");
    }
}

fn check_fixed_work_suite(options: &Options) {
    if options.fixed_work && options.suite != Suite::V8V7 {
        usage("--fixed-work measures V8-v7 fixtures only");
    }
}

fn check_jit_options(options: &Options) {
    if options.jit_diagnostics && options.jit_mode != JitMode::Jit {
        usage("--jit-diagnostics requires --suite jetstream3");
    }
    if options.jit_wasm_root.is_some()
        && (options.jit_mode != JitMode::Jit || options.suite != Suite::JetStream3)
    {
        usage("--jit-wasm-root requires --suite jetstream3");
    }
    if let Some(error) = jit_wasm_root_only_error(
        options.suite,
        options.jit_mode,
        options.jit_wasm_root,
        options.jit_wasm_root_only,
    ) {
        usage(error);
    }
    if let Some(error) = jit_wasm_root_first_error(
        options.suite,
        options.jit_mode,
        options.jit_wasm_root,
        options.jit_wasm_root_first,
        options.jit_wasm_root_only,
    ) {
        usage(error);
    }
    if let Some(error) = jit_wasm_selective_error(
        options.suite,
        options.jit_mode,
        options.jit_wasm_root,
        options.jit_wasm_root_only,
        options.jit_wasm_selective,
    ) {
        usage(error);
    }
    if let Some(error) = jit_wasm_selective_ab_error(options) {
        usage(error);
    }
}

fn check_fixed_work_and_output(options: &Options) {
    if options.quench_peer.is_some() && !options.fixed_work {
        usage("--quench-peer requires --fixed-work");
    }
    if options.fixed_work
        && (options.preflight_only || options.checkpoint.is_some() || options.resume.is_some())
    {
        usage("--fixed-work cannot use preflight or checkpoints");
    }
    if let (Some(checkpoint), Some(output)) = (
        options.checkpoint.as_ref().or(options.resume.as_ref()),
        &options.output,
    ) {
        if checkpoint == output {
            usage("checkpoint and final --out must use different paths");
        }
    }
}

pub(crate) fn required_path(args: &mut impl Iterator<Item = String>, option: &str) -> PathBuf {
    args.next()
        .map(PathBuf::from)
        .unwrap_or_else(|| usage(&format!("missing value for {option}")))
}

pub(crate) fn required_number(args: &mut impl Iterator<Item = String>, option: &str) -> u64 {
    args.next()
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| usage(&format!("invalid value for {option}")))
}

pub(crate) fn parse_fixture_list(list: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    for name in list.split(',').map(str::trim) {
        if name.is_empty() || !seen.insert(name.to_string()) {
            usage("--fixtures must be a non-empty comma-separated list without duplicates");
        }
        names.push(name.to_string());
    }
    names
}

pub(crate) fn fixture_selection_is_valid(suite: Suite, files: &[PathBuf]) -> bool {
    if files.is_empty() {
        return false;
    }
    let names = files
        .iter()
        .filter_map(|file| file.file_name()?.to_str())
        .map(str::to_string)
        .collect::<BTreeSet<_>>();
    if names.len() != files.len()
        || names
            .iter()
            .any(|name| !suite.fixture_names().contains(&name.as_str()))
    {
        return false;
    }
    match suite {
        Suite::JetStream3 => files.iter().all(|file| {
            file.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| suite.fixture(name) == *file)
        }),
        Suite::V8V7 => {
            files.iter().cloned().collect::<BTreeSet<_>>()
                == suite.fixtures().into_iter().collect::<BTreeSet<_>>()
        }
    }
}

#[test]
fn fixed_work_pair_launches_the_selected_mode_on_both_sides() {
    let mut options = initial_options("--all");
    options.quench = std::env::current_exe().unwrap();
    options.quench_peer = Some(options.quench.clone());
    options.fixed_work = true;
    for mode in [JitMode::Jit, JitMode::NoJit] {
        options.jit_mode = mode;
        let pair = crate::engines::quench_pair_specs(&options);
        assert_eq!(pair.len(), 2);
        for engine in pair {
            if mode == JitMode::NoJit {
                assert_eq!(engine.argv, ["--no-jit"]);
                assert_eq!(engine.jit_mode, "interpreter");
                let command = &engine.jit_proof_command;
                assert_eq!(command[1], engine.executable.display().to_string());
                assert!(command[2..].starts_with(&engine.argv));
                assert_eq!(command[2 + engine.argv.len()], "-e");
            } else {
                assert!(engine.argv.is_empty());
                assert_eq!(engine.jit_mode, "enabled-by-default");
                assert_eq!(engine.jit_proof_command[1..], engine.argv);
            }
        }
    }
}
