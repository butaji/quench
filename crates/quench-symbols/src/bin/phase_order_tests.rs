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
            "s", "_Rt", PAGES_REGISTERED, "e", "b", "d", RUN_TEXT_END, ENTRY_COMPILED,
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
            COMPILE_TEXT_END, BOOT_DONE, "boot_sym", BOOT_TEXT_END, REALM_BUILT, "realm_sym",
        ],
        &empty,
    );
    assert_eq!(
        out,
        [
            PAGES_REGISTERED, "run_sym", RUN_TEXT_END, ENTRY_COMPILED, "compile_sym",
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
            PAGES_REGISTERED, "shared", "wasm_run", "cold", RUN_TEXT_END, ENTRY_COMPILED,
            "wasm_parse", COMPILE_TEXT_END, BOOT_DONE, BOOT_TEXT_END, REALM_BUILT
        ]
    );
}
