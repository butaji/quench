use super::*;

const ELF: StencilTarget = StencilTarget::Elf(Arch::X86_64);

fn fixed_source() -> Source {
    Source { inputs: cache::Inputs::new(), layout: UnitLayout::Original }
}

#[test]
fn numeric_layout_excludes_mixed_steps() {
    use library::*;
    let add = Family::number(ADD);
    let layout = UnitLayout::of(ELF, add.join(Family::number(MOVE)));
    assert_eq!(layout, UnitLayout::Numeric);
    assert_eq!(layout.backend(4), Some("--jobs-backend=1"));
    for other in [Family::heap(FIELD_ROW), Family::heap(TYPED_INDEX_ROW)] {
        assert_eq!(UnitLayout::of(ELF, add.join(other)), UnitLayout::Original);
    }
    assert_eq!(UnitLayout::of(StencilTarget::MachOArm64, add), UnitLayout::Original);
}

#[test]
fn indexed_units_preserve_worker_policy_and_exclude_mixed_shards() {
    use library::*;
    let read = Family::heap(TYPED_INDEX_ROW);
    let store = Family::heap(TYPED_STORE_ROW);
    for family in [read, store, read.join(store)] {
        let layout = UnitLayout::of(ELF, family);
        assert!(layout.limit().is_some());
        for target in [StencilTarget::MachOArm64, StencilTarget::Elf(Arch::Aarch64)] {
            let native = UnitLayout::of(target, family);
            assert_eq!(native.limit(), None);
            for workers in [1, shards::MAX_WORKERS] {
                assert_eq!(layout.backend(workers), native.backend(workers));
            }
        }
        assert_eq!(UnitLayout::of(ELF, family.join(Family::heap(FIELD_ROW))), UnitLayout::Original);
    }
}

#[test]
fn unit_limits_distinguish_identical_ir() {
    let base = deps::Inputs::standalone(Vec::new());
    let keys = |layout| {
        let source = Source { layout, ..fixed_source() };
        let (stamp, invocation) = base.specialize(&source, &[]);
        (stamp, invocation.object(""))
    };
    let original = keys(UnitLayout::Original);
    let numeric = keys(UnitLayout::Numeric);
    let indexed = keys(UnitLayout::Indexed(Arch::X86_64));
    assert_eq!(original, keys(UnitLayout::Indexed(Arch::Aarch64)));
    for (left, right) in [(&original, &numeric), (&original, &indexed), (&numeric, &indexed)] {
        assert_ne!(left.0, right.0);
        assert_ne!(left.1, right.1);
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
    let mut keep = Retained::new();
    for result in results {
        result.retain(&mut keep);
    }
    assert_eq!(keep, Retained::from(["shared".into(), "prior".into()]));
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
