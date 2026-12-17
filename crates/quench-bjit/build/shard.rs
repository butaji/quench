//! One shard compile's job (`Shard`, `shard_job`): its rustc arguments (`base_args`, `unoptimized_args`),
//! the key of its object from its unoptimized IR (`Shard::resolve`), and the command its rustc runs under
//! (`shard_command`).

use super::*;

/// The rustc that builds the stencil objects: cargo's, else the one on the path.
pub(super) fn rustc() -> PathBuf {
    env::var_os("RUSTC").map_or_else(|| "rustc".into(), PathBuf::from)
}

/// One shard compile for one cpu: the arguments of its optimized compile (shared base and per-job suffix), its
/// instance files, and where its object's key and IR go. Its object is `OUT_DIR/objects/<key>.o` (`object`), the key
/// discovered from unoptimized IR when the input fingerprint changes.
pub(super) struct Shard<'a> {
    pub(super) family: Family,
    pub(super) base: &'a [String],
    pub(super) suffix: Vec<String>,
    fingerprint: String,
    invocation: cache::Invocation,
    history: cache::History,
    pub(super) envs: GeneratedFiles,
    /// Its rows' compile weight together (`shards::SHARD_WEIGHT`): the heaviest shards start first.
    pub(super) weight: usize,
    /// `OUT_DIR/rows_<cpu>_<shard>`: the stem of its IR, its key and its rustc's peak memory.
    pub(super) stem: PathBuf,
}

/// The exact object selected by one worker and the local rollback it displaced.
pub(super) struct Resolved<'a> {
    pub(super) index: usize,
    inputs: &'a str,
    pub(super) key: String,
    previous: Option<&'a str>,
}

impl Resolved<'_> {
    pub(super) fn retain(self, keep: &mut Retained) {
        keep.insert(self.key);
        keep.extend(self.previous.map(str::to_owned));
    }
}

impl Shard<'_> {
    /// On a cache miss, emits unoptimized LLVM IR (its own arguments less the optimization, no LLVM pass, so every function
    /// a row runs is a definition of its own) and returns the key of the object those rows make (`quench_stencil_key`, `cache`).
    /// This is the shard's type check too: a source error fails here, in seconds, before any optimized compile.
    pub(super) fn resolve(&self, shard: usize) -> Resolved<'_> {
        let key = self
            .history
            .lookup(&self.fingerprint)
            .map_or_else(|| self.discover(shard), str::to_owned);
        let previous = self.history.record(&self.fingerprint, &key, |text| {
            let _ = fs::write(self.stem.with_extension("key"), text);
        });
        Resolved {
            index: shard,
            inputs: &self.fingerprint,
            key,
            previous,
        }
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
        self.invocation.object(&text)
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
                .args(unoptimized_args(self.base))
                .args(&self.suffix)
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
    args.extend(["--cfg", "stencil_build"].map(String::from));
    args
}

/// The CPU-independent inputs of one shard. Each target variant specializes
/// the same plan with its own rustc options and object store key.
pub(super) type ShardPlan = Projection<cache::Inputs>;

pub(super) fn shard_job<'a>(
    out: &Path,
    shard: usize,
    plan: &ShardPlan,
    cpu: Option<&str>,
    base: &'a deps::Inputs,
) -> Shard<'a> {
    let Needs { family, weight, .. } = plan.needs;
    let name = cpu.unwrap_or("native");
    // Discard local debug info in both discovery and codegen. Only symbols
    // and their uses cross the object boundary, never local variable names.
    let mut args = vec![
        "-Zmir-strip-debuginfo=all-locals".to_string(),
        "-Zfewer-names=yes".to_string(),
    ];
    if let Some(cpu) = cpu {
        args.extend(["-C".to_string(), format!("target-cpu={cpu}")]);
    }
    debug_assert_eq!(shard == FIXED_ROWS_SHARD, family == Family::Fixed);
    args.extend(family.args());
    // Not `-C incremental`: rustc's incremental mode partitions and inlines differently (with one codegen unit
    // or 16, and with `-Z inline-mir=yes`), so 116 of 303 sampled rows came out changed and 61 kept relocations
    // that are not holes. A shard is reused whole, by its key, or compiled whole.
    let envs = generated_files(out, shard);
    let (fingerprint, invocation) = base.specialize(plan.body, &args);
    let stem = out.join(format!("rows_{name}_{shard}"));
    let history =
        cache::History::read(&fs::read_to_string(stem.with_extension("key")).unwrap_or_default());
    Shard {
        history,
        fingerprint,
        invocation,
        family,
        base: base.args(),
        suffix: args,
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
        .args([
            "--check-cfg", "cfg(quench_unoptimized)",
            "--check-cfg", "cfg(fixed_rows)",
            "--check-cfg", "cfg(stencil_js)",
            "--check-cfg", "cfg(stencil_linear)",
            "--check-cfg", "cfg(stencil_build)",
            "--check-cfg", family::FAMILY_CFG,
            "-Adead_code",
        ]);
    command
}

#[test]
fn shard_identity_binds_effective_flags_and_cpu() {
    let plan = ShardPlan {
        body: cache::Inputs::new(),
        needs: Needs::FIXED,
    };
    let keys = |flags: &str, cpu| {
        let base = deps::Inputs::standalone(parse_flags(flags));
        let job = shard_job(Path::new("."), FIXED_ROWS_SHARD, &plan, cpu, &base);
        (job.fingerprint, job.invocation.object(""))
    };
    let baseline = VARIANTS[0].1;
    let flags = "-C opt-level=3\n--cfg fixed_rows";
    let first = keys(flags, baseline);
    assert_eq!(
        first,
        keys("# build\n-C  opt-level=3  # speed\n--cfg fixed_rows\n", baseline)
    );
    for other in [
        keys("-C opt-level=2\n--cfg fixed_rows", baseline),
        keys(flags, VARIANTS[1].1),
        keys(&format!("{flags}\n--extern custom=other.rlib"), baseline),
    ] {
        assert_ne!(first.0, other.0);
        assert_ne!(first.1, other.1);
    }
}

/// The exact plan survives branch changes. A recent plan for this checkout
/// and CPU can supply individual matching stamps after a clean or a partial edit.
pub(super) struct SharedPlan {
    exact: PathBuf,
    recent: PathBuf,
}

impl SharedPlan {
    pub(super) fn restore(jobs: &mut [Shard]) -> Option<Self> {
        let mut missing = jobs.iter().enumerate()
            .filter(|(_, job)| job.history.lookup(&job.fingerprint).is_none())
            .peekable();
        missing.peek()?;
        let index = cache::Stamps::index(jobs.iter().flat_map(|job| job.history.stamps()));
        let mut complete = true;
        let mut hits = Vec::new();
        for (i, job) in missing {
            match index.matching(&job.fingerprint) {
                Some(stamp) => hits.push((i, stamp)),
                None => complete = false,
            }
        }
        for (i, stamp) in hits {
            let job = &mut jobs[i];
            job.history.seed(&job.fingerprint, stamp);
        }
        if complete {
            return None;
        }
        Self::restore_in(jobs, shared_cache()?)
    }

    fn restore_in(jobs: &mut [Shard], dir: &Path) -> Option<Self> {
        let mut hash = fnv::Fnv128::new();
        for job in &*jobs {
            hash.field(job.fingerprint.as_bytes());
        }
        let path = dir.join(format!("{}.keys", cache::digest(hash)));
        if let Ok(text) = fs::read_to_string(&path)
            && Self::seed(jobs, &text)
        {
            return None;
        }
        let mut scope = fnv::Fnv128::new();
        scope.field(manifest_dir().as_os_str().as_encoded_bytes());
        scope.field(env::var("TARGET").unwrap_or_default().as_bytes());
        scope.field(jobs.first()?.stem.file_name()?.as_encoded_bytes());
        let recent = dir.join(format!("{}.recent", cache::digest(scope)));
        // A different output directory may have built some of these inputs
        // since our last build. Only an exact fingerprint can seed a job.
        if let Ok(text) = fs::read_to_string(&recent) {
            Self::seed(jobs, &text);
        }
        Some(Self {
            exact: path,
            recent,
        })
    }

    fn seed(jobs: &mut [Shard], text: &str) -> bool {
        let Some((check, body)) = text.split_once('\n') else {
            return false;
        };
        if Self::checksum(body) != check {
            return false;
        }
        let Some(stamps) = body
            .lines()
            .map(cache::Stamp::parse)
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let Some(index) = cache::Stamps::plan(&stamps) else {
            return false;
        };
        // Check every job even when the recent plan has a different length.
        let mut complete = true;
        for job in jobs {
            complete &= index.matching(&job.fingerprint)
                .is_some_and(|stamp| job.history.seed(&job.fingerprint, stamp));
        }
        complete
    }

    fn checksum(body: &str) -> String {
        let mut hash = fnv::Fnv128::new();
        hash.field(body.as_bytes());
        cache::digest(hash)
    }

    /// Workers finish out of order. Restore the positional order consumed by seed.
    fn body(resolved: &mut [Resolved]) -> String {
        resolved.sort_unstable_by_key(|stamp| stamp.index);
        let mut body = String::new();
        for stamp in resolved {
            use std::fmt::Write;
            writeln!(body, "{} {}", stamp.inputs, stamp.key).unwrap();
        }
        body
    }

    pub(super) fn publish(self, out: &Path, resolved: &mut [Resolved]) {
        let body = Self::body(resolved);
        let check = Self::checksum(&body);
        publish(out, &[&self.exact, &self.recent], |path| {
            fs::write(path, format!("{check}\n{body}"))
        });
    }
}

#[test]
fn shared_plan_requires_intact_matching_stamps() {
    let plan = ShardPlan {
        body: cache::Inputs::new(),
        needs: Needs::FIXED,
    };
    let base = deps::Inputs::standalone(Vec::new());
    let mut jobs = [shard_job(Path::new("."), FIXED_ROWS_SHARD, &plan, None, &base)];
    let key = cache::digest(fnv::Fnv128::new());
    let input = jobs[0].fingerprint.clone();
    let seal = |body: &str| format!("{}\n{body}", SharedPlan::checksum(body));
    let valid = seal(&format!("{input} {key}\n"));
    for bad in [
        String::new(),
        valid.trim_end().to_string(),
        valid.replace(&key, &input),
        seal(&format!("{key} {input}\n")),
        seal(&format!("{input} truncated\n")),
        seal(&format!("{input} {key}\n{input} {key}\n")),
    ] {
        assert!(!SharedPlan::seed(&mut jobs, &bad));
        assert_eq!(jobs[0].history.lookup(&input), None);
    }
    assert!(SharedPlan::seed(&mut jobs, &valid));
    assert_eq!(jobs[0].history.lookup(&input), Some(key.as_str()));
    let mut local = String::new();
    jobs[0].history.record(&input, &key, |text| local = text);
    assert_eq!(local, format!("{input} {key}"));
}

#[test]
fn recent_plan_checks_every_stamp_before_reusing_matching_jobs() {
    let plan = ShardPlan {
        body: cache::Inputs::new(),
        needs: Needs::FIXED,
    };
    let base = deps::Inputs::standalone(Vec::new());
    let mut jobs =
        VARIANTS.map(|(_, cpu)| shard_job(Path::new("."), FIXED_ROWS_SHARD, &plan, cpu, &base));
    let first = &jobs[0].fingerprint;
    let second = &jobs[1].fingerprint;
    let key = cache::digest(fnv::Fnv128::new());
    let seal = |body: &str| format!("{}\n{body}", SharedPlan::checksum(body));
    let broken = seal(&format!("{first} {key}\n{second} truncated\n"));
    let changed = seal(&format!("{key} {key}\n{second} {key}\n"));
    assert!(!SharedPlan::seed(&mut jobs, &broken));
    assert!(jobs.iter().all(|job| job.history.is_empty()));
    assert!(!SharedPlan::seed(&mut jobs, &changed));
    assert!(jobs[0].history.is_empty());
    assert_eq!(
        jobs[1].history.lookup(&jobs[1].fingerprint),
        Some(key.as_str())
    );
}

#[test]
fn recent_plan_fills_a_miss_and_preserves_local_rollback() {
    let dir = env::temp_dir().join(format!("quench-recent-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let plan = ShardPlan {
        body: cache::Inputs::new(),
        needs: Needs::FIXED,
    };
    let base = deps::Inputs::standalone(Vec::new());
    let mut jobs = [shard_job(&dir, FIXED_ROWS_SHARD, &plan, None, &base)];
    let input = jobs[0].fingerprint.clone();
    let old = cache::digest(fnv::Fnv128::new());
    jobs[0].history = cache::History::read(&format!("{old} {old}"));
    let pending = SharedPlan::restore_in(&mut jobs, &dir).unwrap();
    let key = SharedPlan::checksum(&input);
    let body = format!("{input} {key}\n");
    let text = format!("{}\n{body}", SharedPlan::checksum(&body));
    fs::write(&pending.recent, text).unwrap();
    assert!(SharedPlan::restore_in(&mut jobs, &dir).is_some());
    let history = &jobs[0].history;
    assert_eq!(history.lookup(&input), Some(key.as_str()));
    let mut local = String::new();
    history.record(&input, &key, |text| local = text);
    assert_eq!(local, format!("{input} {key}\n{old} {old}"));
    fs::remove_file(pending.recent).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn workers_publish_in_plan_order_and_retain_only_live_keys() {
    let stamp = |index, inputs, key: &str, previous| Resolved {
        index,
        inputs,
        key: key.to_owned(),
        previous,
    };
    let mut results = [
        stamp(1, "second", "shared", Some("prior")),
        stamp(0, "first", "shared", None),
    ];
    assert_eq!(SharedPlan::body(&mut results), "first shared\nsecond shared\n");
    let mut keep = Retained::new();
    for result in results {
        result.retain(&mut keep);
    }
    assert_eq!(keep, Retained::from(["shared".into(), "prior".into()]));
}

#[test]
fn fingerprints_follow_swapped_jobs_and_a_shorter_recent_plan() {
    let plan = ShardPlan { body: cache::Inputs::new(), needs: Needs::FIXED };
    let base = deps::Inputs::standalone(Vec::new());
    let mut jobs = VARIANTS.map(|(_, cpu)| shard_job(Path::new("."), FIXED_ROWS_SHARD, &plan, cpu, &base));
    let [a, b] = jobs.each_ref().map(|job| job.fingerprint.clone());
    let first = SharedPlan::checksum(&a);
    let second = SharedPlan::checksum(&b);
    let body = format!("{b} {second}\n");
    let text = format!("{}\n{body}", SharedPlan::checksum(&body));
    assert!(!SharedPlan::seed(&mut jobs, &text));
    assert!(jobs[0].history.is_empty());
    assert_eq!(jobs[1].history.lookup(&b), Some(second.as_str()));
    jobs[0].history = cache::History::read(&body);
    jobs[1].history = cache::History::read(&format!("{a} {first}"));
    assert!(SharedPlan::restore(&mut jobs).is_none());
    assert_eq!(jobs[0].history.lookup(&a), Some(first.as_str()));
    assert_eq!(jobs[1].history.lookup(&b), Some(second.as_str()));
}
