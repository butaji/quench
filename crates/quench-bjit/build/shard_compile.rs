//! Compiles the shards of one CPU: each shard's object from the store, the shared cache, or a fresh rustc run, and the
//! merge of their rows into the library.

use super::*;

/// The same CPU-specific jobs and publication survive either a full
/// compile or a change that resolves back to the installed objects.
pub(super) struct Library<'a> {
    pub(super) name: &'static str,
    pub(super) jobs: Vec<Shard<'a>>,
    pending: Option<SharedPlan>,
}

impl<'a> Library<'a> {
    pub(super) fn new(name: &'static str, mut jobs: Vec<Shard<'a>>) -> Self {
        select_pairs(&mut jobs);
        let pending = SharedPlan::restore(&mut jobs);
        Self { name, jobs, pending }
    }

    /// Only resolve ahead of layout if every unknown input fits in a
    /// single worker wave. Larger edits keep discovery and LLVM overlapped;
    /// reuse cannot be proved while any selected object key is unknown.
    pub(super) fn prepare_for_reuse(&self) -> bool {
        let missing = self.jobs.iter().filter(|job| !job.known()).count();
        if missing == 0 {
            return true;
        }
        if missing > shards::workers(self.jobs.len(), worker_count()) {
            return false;
        }
        thread::scope(|scope| {
            for (index, job) in self.jobs.iter().enumerate() {
                if !job.known() {
                    scope.spawn(move || {
                        job.prepare(index);
                    });
                }
            }
        });
        true
    }

    pub(super) fn reuse(&mut self, keep: &mut Retained) {
        let resolved = self.jobs.iter().enumerate().map(|(i, job)| job.resolve(i)).collect();
        finish(self.pending.take(), &self.jobs, resolved, keep);
    }
}

/// Compiles every shard of this CPU variant whose object is not cached (at most `shards::workers` rustc processes at
/// once), reads each object's rows, and returns the checked shards for one library.
pub(super) fn compile_shards(
    library: &mut Library,
    target: StencilTarget,
    keep: &mut Retained,
) -> Vec<(Rows, Counts)> {
    let parallelism = worker_count();
    let jobs = &library.jobs;
    // The shards likely to compile first (no object under the key of their last run), heaviest first so the longest
    // compiles do not start last and run alone; then the likely cached ones, whose rows the workers then read and
    // check beside the last compiles rather than ahead of them.
    let order = compile_order(jobs);
    let (resolved, built) = compile_in_workers(jobs, &order, parallelism, target);
    // Every shard is checked before the build fails, so one run names every row that breaks a check.
    assert_rows_pass();
    finish(library.pending.take(), jobs, resolved, keep);
    built
}

fn finish(pending: Option<SharedPlan>, jobs: &[Shard], mut resolved: Vec<Resolved>, keep: &mut Retained) {
    if let Some(plan) = pending {
        plan.publish(jobs[0].stem.parent().expect("OUT_DIR"), &mut resolved);
    }
    for stamp in resolved {
        stamp.retain(keep);
    }
}

/// Compiles the shards of `jobs` in `order` on `parallelism` workers, each reading its object's rows
/// as the target decodes them, and returns every worker's rows and counts.
fn compile_in_workers<'a>(
    jobs: &'a [Shard],
    order: &[usize],
    parallelism: usize,
    target: StencilTarget,
) -> (Vec<Resolved<'a>>, Vec<(Rows, Counts)>) {
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        let workers: Vec<_> = (0..shards::workers(jobs.len(), parallelism))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let Some(&shard) = order.get(next.fetch_add(1, Ordering::Relaxed)) else {
                            return done;
                        };
                        let job = &jobs[shard];
                        if let Some(pair) = job.pair {
                            let (left, right) = pair.indices(shard);
                            if !jobs[left].known() && !jobs[right].known() {
                                jobs[left].prepare_pair(left, &jobs[right]);
                            }
                        }
                        let stamp = job.resolve(shard);
                        let object = fs::read(compile(job, &stamp, parallelism)).unwrap();
                        let rows = stencil_rows(target, shards::unpack(&object));
                        done.push((stamp, rows));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a shard worker"))
            .unzip()
    })
}

/// Pairs eligible jobs once, by shard index, before history is restored.
fn select_pairs(jobs: &mut [Shard]) {
    for left in 0..jobs.len() {
        if jobs[left].pair.is_some() {
            continue;
        }
        let right = find_pair_mate(
            jobs.len(),
            left,
            |right| jobs[right].pair.is_none(),
            |right| jobs[left].can_pair(&jobs[right]),
        );
        if let Some(right) = right {
            jobs[left].pair = Some(PairMember::First(right));
            jobs[right].pair = Some(PairMember::Second(left));
        }
    }
}

fn find_pair_mate(
    len: usize,
    left: usize,
    mut available: impl FnMut(usize) -> bool,
    mut can_pair: impl FnMut(usize) -> bool,
) -> Option<usize> {
    (left + 1..len).find(|&right| available(right) && can_pair(right))
}

/// The rustc processes to run at once: `QUENCH_STENCIL_WORKERS` when it is set, else one per core
/// that fits a discovery pass.
fn worker_count() -> usize {
    env::var("QUENCH_STENCIL_WORKERS")
        .ok()
        .and_then(|jobs| jobs.parse().ok())
        .unwrap_or_else(|| {
            thread::available_parallelism()
                .map_or(1, std::num::NonZero::get)
                .min(memory_workers())
        })
}

type OrderKey = (bool, std::cmp::Reverse<usize>, usize);

fn insert_order_key(order: &mut Vec<OrderKey>, index: usize, built: bool, weight: usize) {
    let key = (built, std::cmp::Reverse(weight), index);
    let at = order.binary_search(&key).unwrap_or_else(|at| at);
    order.insert(at, key);
}

/// The order the shards compile in: indices into `jobs`, those without an object under their key
/// first, and heaviest first within each group.
fn compile_order(jobs: &[Shard]) -> Vec<usize> {
    let mut order = Vec::with_capacity(jobs.len());
    for (index, job) in jobs.iter().enumerate() {
        insert_order_key(&mut order, index, job.was_built(), job.weight);
    }
    order.into_iter().map(|(_, _, index)| index).collect()
}

#[cfg(test)]
mod compile_order_tests {
    use super::insert_order_key;

    fn order(keys: &[(bool, usize)]) -> Vec<usize> {
        let mut ordered = Vec::with_capacity(keys.len());
        for (index, &(built, weight)) in keys.iter().enumerate() {
            insert_order_key(&mut ordered, index, built, weight);
        }
        ordered.into_iter().map(|(_, _, index)| index).collect()
    }

    #[test]
    fn insertion_order_matches_cached_sort_for_all_three_job_keys() {
        let choices = [(false, 0), (false, 1), (true, 0), (true, 1)];
        for &a in &choices {
            for &b in &choices {
                for &c in &choices {
                    let keys = [a, b, c];
                    let mut expected: Vec<_> = (0..keys.len()).collect();
                    expected.sort_by_cached_key(|&index| {
                        (keys[index].0, std::cmp::Reverse(keys[index].1))
                    });
                    assert_eq!(order(&keys), expected, "keys: {keys:?}");
                }
            }
        }
    }
}

/// Panics, naming every row that failed its checks, when any shard's row failed one.
fn assert_rows_pass() {
    let failed = FAILED_ROWS.lock().unwrap();
    assert!(
        failed.is_empty(),
        "{} stencil rows fail their checks:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

/// Returns the shard's object (`object`, under its key): the one in this build's store, else the shared cache's
/// (`shared_cache`), else a fresh optimized compile, published to the shared cache. An object is moved under its key
/// only once rustc succeeds; the rows' checks run on every read, cached or not.
///
/// Every compile holds `MEMORY` for reading. A rustc the kernel killed (out of memory beside the other shards) is
/// run once more holding it for writing, alone, once the shards in flight are done.
fn compile(job: &Shard, stamp: &Resolved, parallelism: usize) -> PathBuf {
    let shard = stamp.index;
    let key = &stamp.key;
    let out = job.stem.parent().expect("OUT_DIR");
    let object = object(out, key);
    if object.is_file() {
        return object;
    }
    fs::create_dir_all(object.parent().unwrap()).unwrap();
    let building = object.with_extension("part");
    // rustc's output: one object per codegen unit (`stencil-rustc-flags.txt`), packed into the shard's object.
    let units = object.with_extension("units");
    let shared = shared_cache().map(|dir| dir.join(format!("{key}.o")));
    if copy_from_cache(shared.as_ref(), &building, &object) {
        return object;
    }
    let output = Pass::object(job.layout).run(&job.stem, shard, |permit, peak| {
        compile_once(job, &units, peak, permit, parallelism)
    });
    assert!(
        output.status.success(),
        "rustc failed on {SOURCE} (shard {shard}): {}",
        output.status
    );
    pack_objects(&units, &building);
    fs::rename(&building, &object).unwrap();
    if let Some(shared) = &shared {
        publish(out, &[shared], |path| fs::copy(&object, path).map(drop));
    }
    object
}

/// Moves the shared cache's object for `shared` to `object` through `building`, if the cache has it; false otherwise.
pub(super) fn copy_from_cache(shared: Option<&PathBuf>, building: &Path, object: &Path) -> bool {
    shared.filter(|path| path.is_file()).is_some_and(|shared| {
        fs::copy(shared, building).is_ok() && fs::rename(building, object).is_ok()
    })
}

/// One rustc run of a shard into `units` (its codegen units' objects), with its peak resident memory sampled into `peak`.
pub(super) fn compile_once(
    job: &Shard,
    units: &Path,
    peak: &AtomicU64,
    permit: Admission,
    parallelism: usize,
) -> std::process::Output {
    let _ = fs::remove_dir_all(units);
    fs::create_dir_all(units).unwrap();
    let mut command = shard_command();
    if let Some(jobs) = job.layout.backend(parallelism) {
        command.args(["-Zunstable-options", jobs]);
    }
    command
        .args(job.base)
        .args(&job.suffix)
        .arg("--out-dir")
        .arg(units)
        .arg(SOURCE);
    run_yielding(&job.envs, command, peak, permit)
}

/// Runs a shard's rustc `command` (its unoptimized IR or its optimized compile) as the kernel's first out-of-memory
/// victim (`Admission::started`), with its peak resident memory sampled into `peak`. Every shard rustc runs so: one
/// beside the runtime crates at the default `oom_score_adj` let the kernel kill quench-runtime-engine instead
/// (2026-12-11: four IR emits of a hot edit beside the engine's 8-11 GB failed the build at -j4).
pub(super) fn run_yielding(
    envs: &GeneratedFiles,
    mut command: Command,
    peak: &AtomicU64,
    permit: Admission,
) -> std::process::Output {
    let child = command
        .envs(bindings(envs))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::inherit())
        .spawn()
        .expect("run rustc");
    let pid = child.id();
    let _flight = permit.started(pid);
    let done = std::sync::atomic::AtomicBool::new(false);
    thread::scope(|scope| {
        let sampler = scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                peak.fetch_max(resident(pid, "VmHWM:"), Ordering::Relaxed);
                thread::park_timeout(std::time::Duration::from_millis(PEAK_SAMPLE_MS));
            }
        });
        let output = child.wait_with_output().expect("run rustc");
        done.store(true, Ordering::Relaxed);
        sampler.thread().unpark();
        output
    })
}

/// Runs a shard's compile `run`: beside the others once the box has `need`, and again if the kernel killed it, beside
/// the others with `RETRY_MEMORY_FACTOR` times that, and alone if it is killed once more.
pub(super) fn run_with_retries(
    shard: usize,
    need: u64,
    run: &impl Fn(Admission) -> std::process::Output,
    peak: &AtomicU64,
) -> std::process::Output {
    let mut output = {
        let _shared = MEMORY
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        run(wait_for_memory(need))
    };
    // A killed shard runs again beside the others once the box has room for it twice over, rather than after every
    // other shard: alone, it was the build's tail. Killed once more, it runs alone, once the box has room for it
    // beside whatever else is compiling (the runtime crates are not shards and do not wait).
    if killed(&output.status) {
        println!(
            "cargo::warning=stencil shard {shard} was killed (likely out of memory); compiling it again"
        );
        output = {
            let _shared = MEMORY
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            run(wait_for_memory(RETRY_MEMORY_FACTOR * need))
        };
    }
    if killed(&output.status) {
        println!("cargo::warning=stencil shard {shard} was killed again; compiling it again alone");
        let _alone = MEMORY
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        wait_for_free_memory(need.max(peak.load(Ordering::Relaxed)));
        output = run(wait_for_memory(need));
    }
    output
}

/// Packs the objects rustc left in `units` (sorted by name) into `building`, then removes `units`.
pub(super) fn pack_objects(units: &Path, building: &Path) {
    let mut objects: Vec<PathBuf> = fs::read_dir(units)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "o"))
        .collect();
    objects.sort_unstable();
    let files = objects.into_iter().map(|path| {
        let file = fs::File::open(path).unwrap();
        (file.metadata().unwrap().len(), file)
    });
    shards::pack(fs::File::create(building).unwrap(), files).unwrap();
    let _ = fs::remove_dir_all(units);
}

/// The stencil libraries this target builds. `VARIANTS` are x86-64 cpu levels; another target has the one baseline
/// table, built without a `-C target-cpu` (which for an AArch64 target is not a cpu at all).
pub(super) fn variants_for(
    arch: Arch,
    out: &Path,
) -> &'static [(&'static str, Option<&'static str>)] {
    if arch != Arch::X86_64 {
        &[("BASELINE", None)]
    } else if builds_v3(out) {
        &VARIANTS
    } else {
        &VARIANTS[..1]
    }
}
