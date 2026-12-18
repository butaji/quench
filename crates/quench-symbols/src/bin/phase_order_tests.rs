use super::*;

fn at(lifetime: Phase, parts: &[u32]) -> Placement {
    Placement { lifetime, starts: false, parts: parts.to_vec() }
}

fn region_placements() -> HashMap<String, Placement> {
    HashMap::from([
        ("a".to_owned(), at(Phase::Boot, &[1])),
        ("r".to_owned(), at(Phase::Realm, &[1])),
        ("b".to_owned(), at(Phase::Run, &[2])),
        ("c".to_owned(), at(Phase::Compile, &[1])),
        ("e".to_owned(), at(Phase::Run, &[0, 2])),
        ("s".to_owned(), Placement { starts: true, ..at(Phase::Realm, &[0]) }),
        ("_Rt".to_owned(), Placement { starts: true, ..at(Phase::Run, &[0]) }),
    ])
}

#[test]
fn crate_hashes_and_lto_suffixes_are_stable() {
    assert_eq!(stable("_RNvCs1qBedkSY2sM_4core3foo.llvm.123"), "_RNvCs_4core3foo");
    assert_eq!(stable("plain"), "plain");
}

#[test]
fn regions_follow_the_lifetime_and_put_the_smallest_programs_code_first() {
    let placements = region_placements();
    let out = partition(&["r", "a", "b", "c", "d", "e", "s"], &placements);
    assert_eq!(
        out,
        [
            "s", "_Rt", PAGES_REGISTERED, "e", "b", "d", RUN_TEXT_END, ENTRY_COMPILED, PROGRAM_PREPARED,
            "c", COMPILE_TEXT_END, BOOT_DONE, "a", BOOT_TEXT_END, REALM_BUILT, "r"
        ]
    );
}

#[test]
fn unprofiled_symbols_keep_their_prior_phase_region() {
    let empty = HashMap::new();
    let out = partition(
        &[
            "run_sym", RUN_TEXT_END, ENTRY_COMPILED, "compile_sym",
            PROGRAM_PREPARED, COMPILE_TEXT_END, BOOT_DONE, "boot_sym", BOOT_TEXT_END, REALM_BUILT, "realm_sym",
        ],
        &empty,
    );
    assert_eq!(
        out,
        [
            PAGES_REGISTERED, "run_sym", RUN_TEXT_END, ENTRY_COMPILED, PROGRAM_PREPARED, "compile_sym",
            COMPILE_TEXT_END, BOOT_DONE, "boot_sym", BOOT_TEXT_END, REALM_BUILT, "realm_sym",
        ]
    );
}

#[test]
fn process_entry_symbols_stay_in_start_block() {
    let empty = HashMap::new();
    let out = partition(&["run_sym", "_start", "_RNvNtCs_3std2rt19lang_start_internal"], &empty);
    let reg = out.iter().position(|&s| s == PAGES_REGISTERED).unwrap();
    assert!(out[..reg].contains(&"_start"));
    assert!(out[..reg].contains(&"_RNvNtCs_3std2rt19lang_start_internal"));
    assert!(out[reg + 1..].contains(&"run_sym"));
}

#[test]
fn secondary_profiles_do_not_demote_or_displace_primary() {
    let mut map = HashMap::from([("shared".to_owned(), at(Phase::Run, &[0]))]);
    let extra = HashMap::from([
        ("shared".to_owned(), at(Phase::Realm, &[10])),
        ("wasm_parse".to_owned(), at(Phase::Compile, &[10])),
        ("wasm_run".to_owned(), at(Phase::Run, &[11])),
    ]);
    merge_secondary(&mut map, extra);
    let out = partition(&["wasm_run", "shared", "wasm_parse", "cold"], &map);
    assert_eq!(
        out,
        [
            PAGES_REGISTERED, "shared", "wasm_run", "cold", RUN_TEXT_END, ENTRY_COMPILED, PROGRAM_PREPARED,
            "wasm_parse", COMPILE_TEXT_END, BOOT_DONE, BOOT_TEXT_END, REALM_BUILT
        ]
    );
}

fn profile(dir: &std::path::Path, name: &str, parts: &[(&str, &str)]) -> String {
    let base = dir.join(name);
    for (suffix, contents) in parts {
        std::fs::write(format!("{}{}", base.display(), suffix), contents).unwrap();
    }
    base.display().to_string()
}

#[test]
fn prepare_only_projects_to_compile_but_later_program_use_stays_realm() {
    let dir = std::env::temp_dir().join(format!("quench-phase-order-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let prepare = profile(
        &dir,
        "prepare",
        &[(".1", "desc: Trigger: quench_program_prepared\nfn=prep_only\nfn=multi\nfn=cross\n"),
          (".2", "desc: Trigger: quench_realm_built\nfn=multi\n"),
          ("", "desc: Trigger: termination\n")],
    );
    let later_run = profile(
        &dir,
        "run",
        &[(".1", "desc: Trigger: quench_program_prepared\nfn=multi\n"),
          ("", "desc: Trigger: termination\nfn=multi\nfn=cross\n")],
    );
    let (placements, _) = collect_group(&[prepare.clone(), later_run.clone()], 0).unwrap();
    assert_eq!(placements["prep_only"].lifetime, Phase::Compile);
    // One profile's last use is Realm and another's is Run. Prepare is treated as Realm when
    // taking the cross-profile minimum, preserving the previous shared-symbol placement.
    assert_eq!(placements["multi"].lifetime, Phase::Realm);
    assert_eq!(placements["cross"].lifetime, Phase::Realm);
    let (reversed, _) = collect_group(&[later_run, prepare], 0).unwrap();
    assert_eq!(reversed["cross"].lifetime, Phase::Realm);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn prepare_followed_by_run_within_one_profile_keeps_run_lifetime() {
    let dir = std::env::temp_dir().join(format!("quench-phase-order-later-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let base = profile(
        &dir,
        "program",
        &[(".1", "desc: Trigger: quench_program_prepared\nfn=shared\n"),
          ("", "desc: Trigger: termination\nfn=shared\n")],
    );
    let (latest, _) = program_runs(&base, &mut HashSet::new()).unwrap();
    assert_eq!(latest["shared"], Phase::Run);
    std::fs::remove_dir_all(dir).unwrap();
}
