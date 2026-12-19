//! One shard compile's job (`Shard`, `shard_job`): its rustc arguments (`base_args`, `unoptimized_args`),
//! the key of its object from its unoptimized IR (`Shard::resolve`), and the command its rustc runs under
//! (`shard_command`).

use super::*;
use std::sync::OnceLock;

#[path = "shard/batch.rs"]
mod batch;

/// The rustc that builds the stencil objects: cargo's, else the one on the path.
pub(super) fn rustc() -> PathBuf {
    env::var_os("RUSTC").map_or_else(|| "rustc".into(), PathBuf::from)
}

/// One shard compile for one cpu: the arguments of its optimized compile (shared base and per-job suffix), its
/// instance files, and where its object's key and IR go. Its object is `OUT_DIR/objects/<key>.o` (`object`), the key
/// discovered from unoptimized IR when the input fingerprint changes.
pub(super) struct Shard<'a> {
    pub(super) layout: UnitLayout,
    pub(super) base: &'a [String],
    pub(super) suffix: Vec<String>,
    fingerprint: String,
    invocation: cache::Invocation,
    history: cache::History,
    discovered: OnceLock<String>,
    pub(super) pair: Option<PairMember>,
    pub(super) envs: GeneratedFiles,
    /// Its rows' compile weight together (`shards::SHARD_WEIGHT`): the heaviest shards start first.
    pub(super) weight: usize,
    /// `OUT_DIR/rows_<cpu>_<shard>`: the stem of its IR, its key and its rustc's peak memory.
    pub(super) stem: PathBuf,
}

/// The exact object selected by one worker and the local rollback it displaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PairMember {
    First(usize),
    Second(usize),
}

impl PairMember {
    pub(super) fn indices(self, shard: usize) -> (usize, usize) {
        match self {
            Self::First(mate) => (shard, mate),
            Self::Second(mate) => (mate, shard),
        }
    }
}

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
    pub(super) fn known(&self) -> bool {
        self.selected_key().is_some()
    }

    pub(super) fn selected_object(&self) -> Option<PathBuf> {
        let key = self.selected_key()?;
        Some(object(self.stem.parent()?, key))
    }

    /// On a cache miss, emits unoptimized LLVM IR (its own arguments less the optimization, no LLVM pass, so every function
    /// a row runs is a definition of its own) and returns the key of the object those rows make (`quench_stencil_key`, `cache`).
    /// This is the shard's type check too: a source error fails here, in seconds, before any optimized compile.
    pub(super) fn resolve(&self, shard: usize) -> Resolved<'_> {
        let key = self.prepare(shard).to_owned();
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

    pub(super) fn prepare(&self, shard: usize) -> &str {
        self.selected_key().unwrap_or_else(|| {
            self.discovered.get_or_init(|| self.discover(shard))
        })
    }

    pub(super) fn can_pair(&self, other: &Self) -> bool {
        batch::can_pair(self, other)
    }

    pub(super) fn prepare_pair(&self, shard: usize, other: &Self) -> &str {
        batch::prepare_pair(self, shard, other)
    }

    fn selected_key(&self) -> Option<&str> {
        self.history
            .lookup(&self.fingerprint)
            .or_else(|| self.discovered.get().map(String::as_str))
    }

    fn discover(&self, shard: usize) -> String {
        let ll = self.stem.with_extension("ll");
        let status = batch::emit_ir(self, shard, &self.stem, &ll, &self.envs);
        assert!(
            status.success(),
            "rustc failed on {SOURCE} (shard {shard}, {:?}): {status}",
            self.suffix
        );
        let text = fs::read_to_string(&ll).unwrap_or_else(|e| panic!("read {}: {e}", ll.display()));
        let _ = fs::remove_file(&ll);
        if self.pair.is_some() && self.pair_domain() {
            if let Some(key) = self.invocation.normalized_object(&text) {
                return key;
            }
        }
        self.invocation.object(&text)
    }

    fn pair_domain(&self) -> bool {
        matches!(self.layout, UnitLayout::Numeric | UnitLayout::Indexed(Arch::X86_64))
    }

    /// Whether the store holds the object of the key this shard had on its last run: likely cached now too.
    pub(super) fn was_built(&self) -> bool {
        self.selected_object().is_some_and(|path| path.is_file())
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
pub(super) fn base_args(arch: Arch) -> Vec<String> {
    let mut args = vec![
        "--target".to_string(),
        env::var("TARGET").expect("cargo sets TARGET"),
    ];
    // Every AArch64 target has NEON (ASIMD) in its architectural baseline, and an Apple one has no
    // other vector unit: the stencil words name `vreg` operands for it, which rustc admits only
    // where the feature is enabled for the crate it compiles.
    if arch == Arch::Aarch64 {
        args.extend(["-C".to_string(), "target-feature=+neon".to_string()]);
    }
    args.extend(rustc_flags());
    args.extend(["--cfg", "stencil_build"].map(String::from));
    args
}

/// The CPU-independent inputs of one shard. Each target variant specializes
/// the same plan with its own rustc options and object store key.
pub(super) type ShardPlan = Projection<Source>;

pub(super) struct Source {
    pub(super) inputs: cache::Inputs,
    pub(super) layout: UnitLayout,
}

/// Project LLVM module boundaries and optimizer concurrency together.
/// A shard remains one rustc front end and one cache entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UnitLayout {
    Original,
    Numeric,
    Mixed,
    Heap,
    Indexed(Arch),
}

impl UnitLayout {
    pub(super) fn of(target: StencilTarget, part: &Part<'_>) -> Self {
        let family = part.needs.family;
        let arch = target.arch();
        if family.indexed_only() {
            return Self::Indexed(arch);
        }
        if arch != Arch::X86_64 || !matches!(family, Family::Js(_)) {
            return Self::Original;
        }
        if !family::Module::Numeric.enabled(family) {
            return Self::Heap;
        }
        // A fused pair is one residual. Independent Number and heap steps
        // need a larger unit to preserve dense access instruction selection.
        if family.numeric_only()
            || part.body.iter().copied().flatten().all(|row| matches!(row.body, Row::Sequence(_)))
        {
            Self::Numeric
        } else {
            Self::Mixed
        }
    }

    /// Bound expanded IR per optimizer. Heap rows inline guards and fallback.
    /// Indexed batches also run multiple optimizers in the same process.
    pub(super) fn limit(self) -> Option<usize> {
        // Keep the dense block with the tail of the Number rows. Smaller
        // numeric units cut through the block and change its machine code.
        const MIXED_ROWS: usize = 384;
        const NUMERIC_ROWS: usize = 128;
        const HEAP_ROWS: usize = 16;
        const INDEXED_ROWS: usize = 8;
        match self {
            Self::Mixed => Some(MIXED_ROWS),
            Self::Numeric => Some(NUMERIC_ROWS),
            Self::Heap => Some(HEAP_ROWS),
            Self::Indexed(Arch::X86_64) => Some(INDEXED_ROWS),
            Self::Original | Self::Indexed(Arch::Aarch64) => None,
        }
    }

    pub(super) fn units(self, members: &[Instance]) -> std::slice::Chunks<'_, Instance> {
        members.chunks(self.limit().unwrap_or(usize::MAX))
    }

    pub(super) fn backend(self, workers: usize) -> Option<&'static str> {
        match (self, workers) {
            (Self::Original | Self::Mixed, _) => None,
            (Self::Indexed(_), 1) => Some("--jobs-backend=3"),
            (Self::Indexed(_), _) => Some("--jobs-backend=2"),
            (Self::Numeric | Self::Heap, _) => Some("--jobs-backend=1"),
        }
    }
}

/// Object identity and the compiler both consume this target and family projection.
fn shard_args(target: StencilTarget, family: Family, cpu: Option<&str>) -> Vec<String> {
    // Discard local debug info in both discovery and codegen. Only symbols
    // and their uses cross the object boundary, never local variable names.
    let mut args = vec![
        "-Zmir-strip-debuginfo=all-locals".to_string(),
        "-Zfewer-names=yes".to_string(),
    ];
    if let Some(cpu) = cpu {
        args.extend(["-C".to_string(), format!("target-cpu={cpu}")]);
    }
    args.extend(family.args());
    args.extend(target.section_flag(family).map(String::from));
    args
}

fn history(stem: &Path) -> cache::History {
    cache::History::read(&fs::read_to_string(stem.with_extension("key")).unwrap_or_default())
}

pub(super) fn shard_job<'a>(
    out: &Path,
    shard: usize,
    plan: &ShardPlan,
    target: StencilTarget,
    cpu: Option<&str>,
    base: &'a deps::Inputs,
) -> Shard<'a> {
    let Needs { family, weight, .. } = plan.needs;
    let name = cpu.unwrap_or("native");
    debug_assert_eq!(shard == FIXED_ROWS_SHARD, family == Family::Fixed);
    let args = shard_args(target, family, cpu);
    // Not `-C incremental`: rustc's incremental mode partitions and inlines differently (with one codegen unit
    // or 16, and with `-Z inline-mir=yes`), so 116 of 303 sampled rows came out changed and 61 kept relocations
    // that are not holes. A shard is reused whole, by its key, or compiled whole.
    let envs = generated_files(out, shard);
    let (fingerprint, invocation) = base.specialize(&plan.body, &args);
    let stem = out.join(format!("rows_{name}_{shard}"));
    let history = history(&stem);
    Shard {
        history,
        discovered: OnceLock::new(),
        pair: None,
        fingerprint,
        invocation,
        layout: plan.body.layout,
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

/// The exact plan survives branch changes. A recent plan for this checkout
/// and CPU can supply individual matching stamps after a clean or a partial edit.
pub(super) struct SharedPlan {
    exact: PathBuf,
    recent: PathBuf,
}

impl SharedPlan {
    pub(super) fn restore(jobs: &mut [Shard]) -> Option<Self> {
        let mut missing = jobs.iter().enumerate()
            .filter(|(_, job)| !job.known())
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

#[cfg(test)]
#[path = "shard_tests.rs"]
mod tests;
