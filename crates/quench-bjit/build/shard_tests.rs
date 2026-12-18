use super::*;
use super::super::shard_compile::Library;

const ELF: StencilTarget = StencilTarget::Elf(Arch::X86_64);

fn fixed_source() -> Source {
    Source { inputs: cache::Inputs::new(), layout: UnitLayout::Original }
}

#[test]
fn unit_limits_distinguish_identical_ir() {
    let base = deps::Inputs::standalone(Vec::new());
    let keys = |layout| {
        let source = Source { layout, ..fixed_source() };
        let (stamp, invocation) = base.specialize(&source, &[]);
        (stamp, invocation.object(""))
    };
    use UnitLayout::*;
    let layouts = [Original, Numeric, Mixed, Heap, Indexed(Arch::X86_64)];
    assert_eq!(keys(Original), keys(Indexed(Arch::Aarch64)));
    let identities = layouts.map(keys);
    for (i, left) in identities.iter().enumerate() {
        for right in &identities[..i] {
            assert_ne!(left.0, right.0);
            assert_ne!(left.1, right.1);
        }
    }
}

#[test]
fn only_x86_elf_steps_share_function_sections() {
    let steps = Family::number(library::ADD).join(Family::heap(library::FIELD_ROW));
    let packed = |target, family| {
        shard_args(target, family, None).iter().any(|arg| arg == "-Zfunction-sections=no")
    };
    assert!(packed(ELF, steps));
    for family in [Family::Fixed, Family::Call, Family::Wasm, Family::Regexp] {
        assert!(!packed(ELF, family));
    }
    assert!(!packed(StencilTarget::Elf(Arch::Aarch64), steps));
    assert!(!packed(StencilTarget::MachOArm64, steps));
}

#[test]
fn shard_identity_binds_effective_flags_and_cpu() {
    let plan = ShardPlan {
        body: fixed_source(),
        needs: Needs::FIXED,
    };
    let keys = |flags: &str, cpu| {
        let base = deps::Inputs::standalone(parse_flags(flags));
        let job = shard_job(Path::new("."), FIXED_ROWS_SHARD, &plan, ELF, cpu, &base);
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

#[test]
fn prepared_key_is_selected_and_recorded() {
    let dir = env::temp_dir().join(format!("quench-prepared-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let plan = ShardPlan { body: fixed_source(), needs: Needs::FIXED };
    let base = deps::Inputs::standalone(Vec::new());
    let mut job = shard_job(&dir, FIXED_ROWS_SHARD, &plan, ELF, None, &base);
    let input = job.fingerprint.clone();
    let key = cache::digest(fnv::Fnv128::new());
    let displaced = "b".repeat(32);
    let prior = "c".repeat(32);
    job.history = cache::History::read(&format!("{prior} {displaced}"));
    job.discovered.set(key.clone()).unwrap();
    assert_eq!(job.selected_object(), Some(object(&dir, &key)));

    let resolved = job.resolve(FIXED_ROWS_SHARD);
    assert_eq!(resolved.key, key);
    assert_eq!(history(&job.stem).lookup(&input), Some(key.as_str()));
    let mut retained = Retained::default();
    resolved.retain(&mut retained);
    assert!(retained.contains(&displaced));
    assert_eq!(
        fs::read_to_string(job.stem.with_extension("key")).unwrap(),
        format!("{input} {key}\n{prior} {displaced}")
    );
    fs::remove_file(job.stem.with_extension("key")).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn shared_plan_requires_intact_matching_stamps() {
    let plan = ShardPlan {
        body: fixed_source(),
        needs: Needs::FIXED,
    };
    let base = deps::Inputs::standalone(Vec::new());
    let mut jobs = [shard_job(Path::new("."), FIXED_ROWS_SHARD, &plan, ELF, None, &base)];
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
        body: fixed_source(),
        needs: Needs::FIXED,
    };
    let base = deps::Inputs::standalone(Vec::new());
    let mut jobs =
        VARIANTS.map(|(_, cpu)| shard_job(Path::new("."), FIXED_ROWS_SHARD, &plan, ELF, cpu, &base));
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
        body: fixed_source(),
        needs: Needs::FIXED,
    };
    let base = deps::Inputs::standalone(Vec::new());
    let mut jobs = [shard_job(&dir, FIXED_ROWS_SHARD, &plan, ELF, None, &base)];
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
    let mut keep = Retained::default();
    for result in results {
        result.retain(&mut keep);
    }
    assert_eq!(
        keep,
        ["shared", "prior"]
            .into_iter()
            .map(str::to_owned)
            .collect::<Retained>()
    );
}

#[test]
fn fingerprints_follow_swapped_jobs_and_a_shorter_recent_plan() {
    let plan = ShardPlan { body: fixed_source(), needs: Needs::FIXED };
    let base = deps::Inputs::standalone(Vec::new());
    let mut jobs = VARIANTS.map(|(_, cpu)| shard_job(Path::new("."), FIXED_ROWS_SHARD, &plan, ELF, cpu, &base));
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

#[test]
fn checked_generation_requires_current_objects_and_exact_installed_bytes() {
    let dir = env::temp_dir().join(format!("quench-generation-{}", std::process::id()));
    fs::create_dir_all(dir.join("objects")).unwrap();
    let table = dir.join("rustc_stencils.rs");
    columns::write_empty_table(&dir, &table);
    let plan = ShardPlan { body: fixed_source(), needs: Needs::FIXED };
    let base = deps::Inputs::standalone(Vec::new());
    let initial = shard_job(&dir, FIXED_ROWS_SHARD, &plan, ELF, None, &base);
    let key = "a".repeat(32);
    let current = format!("{} {key}", initial.fingerprint);
    let stamp = initial.stem.with_extension("key");
    fs::write(&stamp, &current).unwrap();
    let object = object(&dir, &key);
    fs::write(&object, b"body").unwrap();
    let job = shard_job(&dir, FIXED_ROWS_SHARD, &plan, ELF, None, &base);
    let aliases = Aliases::default();
    let generation = generation::Generation::new(&dir, &table, &aliases);
    let mut libraries = [Library::new("BASELINE", vec![job])];
    assert!(!generation.unchanged(&libraries));
    generation.record(&libraries);
    assert!(generation.unchanged(&libraries));
    let (parts, sizes) = columns::paths(&dir, "BASELINE");
    for path in parts.map(|(_, path)| path).into_iter().chain([sizes, table.clone(), object]) {
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, b"edit").unwrap();
        assert!(!generation.unchanged(&libraries));
        fs::write(path, bytes).unwrap();
    }
    assert!(generation.unchanged(&libraries));
    let displaced = "b".repeat(32);
    libraries[0].jobs[0].history = cache::History::read(&format!("{key} {displaced}"));
    assert!(!generation.unchanged(&libraries));
    libraries[0].jobs[0].history = cache::History::read(&format!("{key} {displaced}\n{current}"));
    let mut keep = Retained::default();
    assert!(generation.reuse(&mut libraries, &mut keep));
    assert_eq!(keep, [key, displaced].into_iter().collect::<Retained>());
    assert!(fs::read_to_string(stamp).unwrap().starts_with(&current));
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
mod preparation_pair_tests {
    use super::*;

    fn jobs<'a>(out: &Path, base: &'a deps::Inputs, families: &[Family]) -> Vec<Shard<'a>> {
        families
            .iter()
            .copied()
            .enumerate()
            .map(|(index, family)| {
                let layout = if family == Family::Fixed {
                    UnitLayout::Original
                } else {
                    UnitLayout::Numeric
                };
                let needs = if family == Family::Fixed {
                    Needs::FIXED
                } else {
                    Needs { family, weight: 1, units: 1 }
                };
                let plan = ShardPlan {
                    body: Source { inputs: cache::Inputs::new(), layout },
                    needs,
                };
                shard_job(
                    out,
                    index,
                    &plan,
                    StencilTarget::Elf(Arch::X86_64),
                    Some("x86-64-v2"),
                    base,
                )
            })
            .collect()
    }

    fn directory(name: &str) -> PathBuf {
        let out = env::temp_dir().join(format!("quench-pair-{name}-{}", std::process::id()));
        fs::create_dir_all(&out).unwrap();
        out
    }

    #[test]
    fn library_pairs_in_index_order_before_restoring_known_history() {
        let out = directory("known");
        let base = deps::Inputs::standalone(Vec::new());
        let number = Family::number(library::ADD);
        let families = [Family::Fixed, number, number, number, number, number];
        let initial = jobs(&out, &base, &families);
        let input = initial[2].fingerprint.clone();
        let key = cache::digest(fnv::Fnv128::new());
        fs::write(initial[2].stem.with_extension("key"), format!("{input} {key}"))
            .unwrap();
        drop(initial);

        let library = Library::new("BASELINE", jobs(&out, &base, &families));
        assert!(library.jobs[2].known());
        assert_eq!(library.jobs[1].pair, Some(PairMember::First(2)));
        assert_eq!(library.jobs[2].pair, Some(PairMember::Second(1)));
        assert_eq!(library.jobs[3].pair, Some(PairMember::First(4)));
        assert_eq!(library.jobs[4].pair, Some(PairMember::Second(3)));
        assert_eq!(library.jobs[5].pair, None);
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn library_leaves_different_argument_groups_and_odd_jobs_single() {
        let out = directory("groups");
        let base = deps::Inputs::standalone(Vec::new());
        let number = Family::number(library::ADD);
        let families = [Family::Fixed, number, Family::Call, number, Family::Call, number];
        let library = Library::new("BASELINE", jobs(&out, &base, &families));
        assert_eq!(library.jobs[1].pair, Some(PairMember::First(3)));
        assert_eq!(library.jobs[3].pair, Some(PairMember::Second(1)));
        assert_eq!(library.jobs[2].pair, Some(PairMember::First(4)));
        assert_eq!(library.jobs[4].pair, Some(PairMember::Second(2)));
        assert_eq!(library.jobs[5].pair, None);
        fs::remove_dir_all(out).unwrap();
    }
}
