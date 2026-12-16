//! One shard compile's job (`Shard`, `shard_job`): its rustc arguments (`base_args`, `unoptimized_args`),
//! the key of its object from its unoptimized IR (`Shard::key`), and the command its rustc runs under
//! (`shard_command`).

use super::*;

/// The rustc that builds the stencil objects: cargo's, else the one on the path.
pub(super) fn rustc() -> PathBuf {
    env::var_os("RUSTC").map_or_else(|| "rustc".into(), PathBuf::from)
}

/// One shard compile for one cpu: the arguments of its optimized compile (`args`, beyond its output and source), its
/// instance files, and where its object's key and IR go. Its object is `OUT_DIR/objects/<key>.o` (`object`), the key
/// discovered from unoptimized IR when the input fingerprint changes.
pub(super) struct Shard {
    pub(super) family: Family,
    pub(super) args: Vec<String>,
    fingerprint: String,
    history: cache::History,
    pub(super) envs: GeneratedFiles,
    /// Its rows' compile weight together (`shards::SHARD_WEIGHT`): the heaviest shards start first.
    pub(super) weight: usize,
    /// `OUT_DIR/rows_<cpu>_<shard>`: the stem of its IR, its key and its rustc's peak memory.
    pub(super) stem: PathBuf,
}

impl Shard {
    /// On a cache miss, emits unoptimized LLVM IR (its own arguments less the optimization, no LLVM pass, so every function
    /// a row runs is a definition of its own) and returns the key of the object those rows make (`quench_stencil_key`, `cache`).
    /// This is the shard's type check too: a source error fails here, in seconds, before any optimized compile.
    pub(super) fn key(&self, shard: usize) -> String {
        let key = self
            .history
            .lookup(&self.fingerprint)
            .map_or_else(|| self.discover(shard), str::to_owned);
        let previous = self.history.record(&self.fingerprint, &key, |text| {
            let _ = fs::write(self.stem.with_extension("key"), text);
        });
        let mut keep = BUILT_KEYS.lock().unwrap();
        keep.insert(key.clone());
        keep.extend(previous.map(str::to_owned));
        key
    }

    fn discover(&self, shard: usize) -> String {
        let ll = self.stem.with_extension("ll");
        let status = self.emit_ir(shard, &ll);
        assert!(
            status.success(),
            "rustc failed on {SOURCE} (shard {shard}, {:?} rows): {status}",
            self.family
        );
        let text = fs::read_to_string(&ll).unwrap_or_else(|e| panic!("read {}: {e}", ll.display()));
        let _ = fs::remove_file(&ll);
        cache::object_key(
            &rustc(),
            &self.args,
            &quench_stencil_key::closure(&text),
        )
    }

    /// Runs rustc on the shard's source, its own arguments less the optimization (`unoptimized_args`), to write its
    /// unoptimized LLVM IR to `ll`, and returns its status. It runs as every shard rustc does (`run_with_retries`,
    /// `run_yielding`): on its last emit's peak memory (`ir.peak`), and again if the kernel killed it.
    fn emit_ir(&self, shard: usize, ll: &Path) -> std::process::ExitStatus {
        let peak_file = self.stem.with_extension("ir.peak");
        let peak = AtomicU64::new(0);
        let run = |permit| {
            let mut command = shard_command();
            command
                .args(unoptimized_args(&self.args))
                .args([
                    "--emit=llvm-ir",
                    "-C",
                    "opt-level=0",
                    "-C",
                    "no-prepopulate-passes",
                    "-o",
                ])
                .arg(ll)
                .arg(SOURCE);
            run_yielding(self, command, &peak, permit)
        };
        let output = run_with_retries(shard, shard_memory_need(&peak_file), &run, &peak);
        let _ = fs::write(&peak_file, peak.load(Ordering::Relaxed).to_string());
        output.status
    }

    /// Whether the store holds the object of the key this shard had on its last run: likely cached now too.
    pub(super) fn was_built(&self) -> bool {
        let out = self.stem.parent().expect("OUT_DIR");
        self.history
            .lookup(&self.fingerprint)
            .is_some_and(|key| object(out, key).is_file())
    }
}

/// The shard's arguments without the optimization flags that its IR build sets itself, and
/// without its `--emit` flags.
fn unoptimized_args(all: &[String]) -> Vec<&str> {
    let mut args = Vec::new();
    let mut at = 0;
    while at < all.len() {
        let arg = &all[at];
        let value = all.get(at + 1).map(String::as_str).unwrap_or_default();
        if arg == "-C"
            && (value.starts_with("opt-level=")
                || value.starts_with("passes=")
                || value.starts_with("codegen-units="))
        {
            at += FLAG_VALUE_STRIDE;
        } else {
            if !arg.starts_with("--emit") {
                args.push(arg.as_str());
            }
            at += 1;
        }
    }
    args
}

/// The arguments of every shard compile beyond its instances and output: the target, the flags file's flags, and
/// the stencil cfgs.
pub(super) fn base_args() -> Vec<String> {
    let mut args = vec![
        "--target".to_string(),
        env::var("TARGET").expect("cargo sets TARGET"),
    ];
    // Every AArch64 target has NEON (ASIMD) in its architectural baseline, and an Apple one has no
    // other vector unit: the stencil words name `vreg` operands for it, which rustc admits only
    // where the feature is enabled for the crate it compiles.
    if args[1].starts_with("aarch64") {
        args.extend(["-C".to_string(), "target-feature=+neon".to_string()]);
    }
    args.extend(rustc_flags());
    args.extend(
        [
            "--check-cfg",
            "cfg(fixed_rows)",
            "--check-cfg",
            "cfg(stencil_js)",
            "--check-cfg",
            "cfg(stencil_build)",
            "--check-cfg",
            catalog::FAMILY_CFG,
            "--cfg",
            "stencil_build",
        ]
        .map(String::from),
    );
    args
}

/// The CPU-independent inputs of one shard. Each target variant specializes
/// the same plan with its own rustc options and object store key.
pub(super) type ShardPlan = Projection<cache::Inputs>;

pub(super) fn shard_job(
    out: &Path,
    shard: usize,
    plan: &ShardPlan,
    cpu: Option<&str>,
    base: &[String],
) -> Shard {
    let Needs { family, weight, .. } = plan.needs;
    let name = cpu.unwrap_or("native");
    let mut args = base.to_vec();
    if let Some(cpu) = cpu {
        args.extend(["-C".to_string(), format!("target-cpu={cpu}")]);
    }
    debug_assert_eq!(shard == FIXED_ROWS_SHARD, family == Family::Fixed);
    args.extend(family.args());
    // Not `-C incremental`: rustc's incremental mode partitions and inlines differently (with one codegen unit
    // or 16, and with `-Z inline-mir=yes`), so 116 of 303 sampled rows came out changed and 61 kept relocations
    // that are not holes. A shard is reused whole, by its key, or compiled whole.
    let envs = generated_files(out, shard);
    let fingerprint = plan.body.fingerprint(&rustc(), &args);
    let stem = out.join(format!("rows_{name}_{shard}"));
    let history =
        cache::History::read(&fs::read_to_string(stem.with_extension("key")).unwrap_or_default());
    Shard {
        history,
        fingerprint,
        family,
        args,
        envs,
        weight,
        stem,
    }
}

/// Shared sources keep their Cargo test gates in standalone rustc invocations.
pub(super) const TEST_GATES: [&str; 4] = [
    "--check-cfg",
    "cfg(test)",
    "--check-cfg",
    r#"cfg(feature, values("test-support"))"#,
];

/// The command a shard's rustc runs under: at the lowest CPU priority where `nice` is on the path (Unix), so the
/// runtime crates, which compile beside the stencils and are the build's critical path, take the cores first and the
/// shards fill the cores they leave idle.
pub(super) fn shard_command() -> Command {
    let nice = Path::new("/usr/bin/nice");
    let mut command = if cfg!(unix) && nice.is_file() {
        let mut command = Command::new(nice);
        command.arg("-n19").arg(rustc());
        command
    } else {
        Command::new(rustc())
    };
    // Each generated shard uses only a slice of the shared runtime modules.
    // These diagnostics neither enable a cfg nor change the object key.
    command
        .args(TEST_GATES)
        .args(["--check-cfg", "cfg(quench_unoptimized)", "-Adead_code"]);
    command
}

#[test]
fn shard_identity_binds_effective_flags_and_cpu() {
    let plan = ShardPlan {
        body: cache::Inputs::new(),
        needs: Needs::FIXED,
    };
    let key = |flags: &str, cpu| {
        shard_job(
            Path::new("."),
            FIXED_ROWS_SHARD,
            &plan,
            cpu,
            &parse_flags(flags),
        )
        .fingerprint
    };
    let baseline = VARIANTS[0].1;
    let flags = "-C opt-level=3\n--cfg fixed_rows";
    let first = key(flags, baseline);
    assert_eq!(
        first,
        key(
            "# build\n-C  opt-level=3  # speed\n--cfg fixed_rows\n",
            baseline
        )
    );
    assert_ne!(first, key("-C opt-level=2\n--cfg fixed_rows", baseline));
    assert_ne!(first, key(flags, VARIANTS[1].1));
}
