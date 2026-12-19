use super::*;

const MAP: &str = "
     100     100        20     4 a.o:(.text.hot)
     200     200         8     1 a.o:(.rodata..Lanon.1.0)
     210     210         8     1 b.o:(.data.rel.ro..Lanon.2.0)
     220     220         8     1 b.o:(.rodata.str1.1)
     230     230         8     1 c.o:(.rodata.str1.1)
     240     240         8     1 <internal>:(.rodata.cst16)
     250     250         0     1 d.o:(.rodata.empty)
   ffff    ffff         4     1 e.o:(.tbss.tls)
";

#[test]
fn map_rows_keep_sized_selected_inputs() {
    let inputs = map_inputs(MAP);
    let names: Vec<_> = inputs.iter().map(|input| input.name).collect();
    assert_eq!(
        names,
        [".text.hot", ".rodata..Lanon.1.0", ".data.rel.ro..Lanon.2.0", ".rodata.str1.1", ".rodata.str1.1"]
    );
    assert_eq!(
        inputs[0],
        Input { start: 0x100, size: 0x20, name: ".text.hot", owner: Some(SectionOwner::Object("a.o")) }
    );
}

#[test]
fn containment_finds_the_section_holding_an_address() {
    let inputs = map_inputs(MAP);
    assert_eq!(containing(&inputs, 0x104).map(|i| inputs[i].name), Some(".text.hot"));
    assert_eq!(containing(&inputs, 0x120), None);
    assert_eq!(containing(&inputs, 0x0), None);
}

fn early_rodata(rodata: &str) -> EarlySelectors {
    EarlySelectors { text: String::new(), rodata: rodata.to_owned(), relro: String::new() }
}

#[test]
fn script_lists_unique_ranked_sections_and_keeps_the_catch_all() {
    let inputs = map_inputs(MAP);
    let index = |name: &str| inputs.iter().position(|input| input.name == name).unwrap();
    let mut ranks = vec![None; inputs.len()];
    ranks[index(".rodata..Lanon.1.0")] = Some(Rank { hot: 0, depth: 0 });
    ranks[index(".data.rel.ro..Lanon.2.0")] = Some(Rank { hot: 1, depth: 0 });
    ranks[index(".rodata.str1.1")] = Some(Rank { hot: 0, depth: 0 });
    let bounds = PhaseBounds::from_hot(&HashMap::new());
    let out = script(
        &inputs,
        &ranks,
        &unique_names(&inputs),
        bounds,
        &EarlySelectors::default(),
        EarlyAnchor::Inline,
    );
    assert!(out.starts_with(INIT_PREFIX));
    let overwrite = out.find(HEADER).unwrap();
    assert!(overwrite >= INIT_PREFIX.len());
    assert!(out.contains(".quench.libc_cold ALIGN(4096) : { __quench_libc_cold_start = .; *libc.a:*(.text .text.*) __quench_libc_cold_end = .; }"));
    assert!(out.contains("*(EXCLUDE_FILE(*libc.a:*) .text .text.*)"));
    assert!(out.contains(".data.rel.ro : { *(\n.data.rel.ro..Lanon.2.0\n) *(EXCLUDE_FILE("), "{out}");
    assert!(out.contains("*(.quench.bootstrap_constants_end) *(EXCLUDE_FILE(*libquench_stencils*.rlib:"), "{out}");
    assert!(out.contains("__quench_stencils_ro_start = .; *libquench_stencils*.rlib:*(.rodata .rodata.*) . = ALIGN(4096); __quench_stencils_ro_end = .;"), "{out}");
    assert!(!out.contains("str1"));
}

#[test]
fn distinct_ranks_emit_separate_clauses() {
    let inputs = vec![
        Input { start: 0x100, size: 16, name: ".rodata.second", owner: None },
        Input { start: 0x200, size: 16, name: ".rodata.first", owner: None },
    ];
    let ranks = vec![Some(Rank { hot: 2, depth: 0 }), Some(Rank { hot: 0, depth: 0 })];
    let bounds = PhaseBounds::from_hot(&HashMap::new());
    let out = script(
        &inputs,
        &ranks,
        &unique_names(&inputs),
        bounds,
        &EarlySelectors::default(),
        EarlyAnchor::Inline,
    );
    let expected = format!(
        "{MERGED_CONSTANTS} *(\n.rodata.first\n) *(\n.rodata.second\n) *(.quench.bootstrap_constants_end) *(EXCLUDE_FILE("
    );
    assert!(out.contains(&expected), "unexpected script:\n{out}");
}

#[test]
fn sections_above_one_page_trail_small_sections_and_bootstrap_end() {
    let inputs = vec![
        Input { start: 0x100, size: PAGE_BYTES + 1, name: ".rodata.big", owner: None },
        Input { start: 0x20000, size: PAGE_BYTES, name: ".rodata.small", owner: None },
    ];
    let ranks = vec![Some(Rank { hot: 0, depth: 0 }), Some(Rank { hot: 5, depth: 0 })];
    let bounds = PhaseBounds::from_hot(&HashMap::new());
    let out = script(
        &inputs,
        &ranks,
        &unique_names(&inputs),
        bounds,
        &EarlySelectors::default(),
        EarlyAnchor::Inline,
    );
    let expected = format!(
        "{MERGED_CONSTANTS} *(\n.rodata.small\n) *(.quench.bootstrap_constants_end) *(\n.rodata.big\n) *(EXCLUDE_FILE("
    );
    assert!(out.contains(&expected), "unexpected script:\n{out}");
    assert_eq!(out.matches("*(.quench.bootstrap_constants_end)").count(), 1, "{out}");
}

fn budget_fixture<'a>(
    names: &'a [String],
    hot: &HashMap<&'a str, u64>,
) -> (Vec<Input<'a>>, Vec<Option<Rank>>) {
    let mut inputs: Vec<Input<'a>> = names
        .iter()
        .enumerate()
        .map(|(i, name)| Input { start: 0x1000 + i as u64 * 0x2000, size: 4096, name, owner: None })
        .collect();
    inputs.push(Input { start: 0x90000, size: 512, name: ".rodata.extra", owner: None });
    let mut ranks: Vec<Option<Rank>> = (0..26).map(|i| Some(Rank { hot: hot["r0"], depth: i })).collect();
    for key in ["s0", "c0", "b0", "z0", "r1"] {
        ranks.push(Some(Rank { hot: hot[key], depth: 0 }));
    }
    (inputs, ranks)
}

#[test]
fn bootstrap_constant_marker_is_emitted_once_before_the_catch_all_without_large_inputs() {
    let bounds = PhaseBounds::from_hot(&HashMap::new());
    let out = script(
        &[],
        &[],
        &HashSet::new(),
        bounds,
        &EarlySelectors::default(),
        EarlyAnchor::Inline,
    );
    assert_eq!(out.matches("*(.quench.bootstrap_constants_end)").count(), 1, "{out}");
    let marker = out.find("*(.quench.bootstrap_constants_end)").unwrap();
    let catch_all = out.find("*(EXCLUDE_FILE(*libquench_stencils*.rlib:").unwrap();
    assert!(marker < catch_all, "marker must be assigned before the catch-all:\n{out}");
}

#[test]
fn selected_early_owner_moves_constants_before_the_remaining_rodata() {
    let out = script(
        &[],
        &[],
        &HashSet::new(),
        PhaseBounds::from_hot(&HashMap::new()),
        &early_rodata("*libc.a:startup.o(.rodata .rodata.*)"),
        EarlyAnchor::ExceptTable,
    );
    let early = out.find("SECTIONS { .quench.early : {").unwrap();
    let rodata = out.find("SECTIONS {\n.rodata : {").unwrap();
    let overwrite = out.find("OVERWRITE_SECTIONS {").unwrap();
    assert!(early < rodata && rodata < overwrite, "unexpected section order:\n{out}");
    assert!(out.contains("*libc.a:startup.o(.rodata .rodata.*)"));
    assert!(out.contains("} INSERT BEFORE .gcc_except_table;"));
    assert!(out.contains("} INSERT AFTER .eh_frame;"));
    assert!(out.contains(TEXT_TAIL));
    assert!(out.contains(".data.rel.ro : {"));
    assert_eq!(out.matches("*(.quench.bootstrap_constants_end)").count(), 1);
}

#[test]
fn selected_early_owner_uses_rela_dyn_anchor_when_unwind_tables_are_discarded() {
    let early = EarlySelectors {
        text: String::new(),
        rodata: "*libc.a:libc-start.o(.rodata .rodata.*)".to_owned(),
        relro: "*libc.a:lc-ctype.o(.data.rel.ro .data.rel.ro.*)".to_owned(),
    };
    let out = script(
        &[],
        &[],
        &HashSet::new(),
        PhaseBounds::from_hot(&HashMap::new()),
        &early,
        EarlyAnchor::RelaDyn,
    );
    let rela = out.find("SECTIONS {\n.quench.early : { *libc.a:libc-start.o(.rodata .rodata.*) }\n.rodata : {").unwrap();
    let overwrite = out.find(HEADER).unwrap();
    assert!(out.starts_with(INIT_PREFIX));
    assert!(rela < overwrite, "{out}");
    assert!(out.contains("} INSERT AFTER .rela.dyn;\nOVERWRITE_SECTIONS"), "{out}");
    assert!(!out[overwrite..].contains(".rodata :"), "{out}");
    assert!(out.contains(".data.rel.ro : { *libc.a:lc-ctype.o(.data.rel.ro .data.rel.ro.*) *(EXCLUDE_FILE("), "{out}");
}

#[test]
fn selected_early_owner_prepends_rodata_when_inline_fallback_is_used() {
    let early = EarlySelectors {
        text: String::new(),
        rodata: "*libc.a:libc-start.o(.rodata .rodata.*)".to_owned(),
        relro: "*libc.a:lc-ctype.o(.data.rel.ro .data.rel.ro.*)".to_owned(),
    };
    let out = script(
        &[],
        &[],
        &HashSet::new(),
        PhaseBounds::from_hot(&HashMap::new()),
        &early,
        EarlyAnchor::Inline,
    );
    assert!(out.starts_with(INIT_PREFIX));
    let overwrite = out.find(HEADER).unwrap();
    assert!(overwrite >= INIT_PREFIX.len());
    assert!(!out.contains(".quench.early"));
    assert!(out.contains(".data.rel.ro : { *libc.a:lc-ctype.o(.data.rel.ro .data.rel.ro.*) *(EXCLUDE_FILE("), "{out}");
    assert!(out.contains(&format!(".rodata : {{ *libc.a:libc-start.o(.rodata .rodata.*) {MERGED_CONSTANTS} *(.quench.bootstrap_constants_end) *(EXCLUDE_FILE(")), "{out}");
}

#[test]
fn stencils_rodata_is_excluded_from_ranked_clauses() {
    let map = " 1000 1000 100 8 /build/libquench_stencils-abc.rlib(stencils.rcgu.o):(.rodata..Lanon.0)\n";
    let inputs: Vec<_> = map.lines().filter_map(map_row).collect();
    let ranks = vec![Some(Rank { hot: 0, depth: 0 })];
    let out = script(
        &inputs,
        &ranks,
        &unique_names(&inputs),
        PhaseBounds::from_hot(&HashMap::new()),
        &EarlySelectors::default(),
        EarlyAnchor::Inline,
    );
    assert!(!out.contains("stencils.rcgu.o"), "{out}");
    assert!(!out.contains(".rodata..Lanon.0"), "{out}");
    assert!(out.contains("__quench_stencils_ro_start = .; *libquench_stencils*.rlib:*(.rodata .rodata.*)"), "{out}");
}

#[test]
fn phase_and_run_budgets_split_large_ranked_sets() {
    let order = format!("s0\n{START_END}\nr0\nr1\n{RUN_END}\nc0\n{COMPILE_END}\nb0\n{BOOT_END}\nz0\n");
    let bounds = PhaseBounds::from_hot(&hot_ranks(&order));
    let names: Vec<String> = (0..30).map(|i| format!(".rodata.s{i}")).collect();
    let hot = hot_ranks(&order);
    let (inputs, ranks) = budget_fixture(&names, &hot);
    let out = script(
        &inputs,
        &ranks,
        &unique_names(&inputs),
        bounds,
        &EarlySelectors::default(),
        EarlyAnchor::Inline,
    );
    let (_, rodata) = out.split_once("\n.rodata :").unwrap();
    assert!(rodata.matches("*(").count() >= 15, "expected phase + run buckets:\n{out}");
    assert!(rodata.matches("*(").count() <= 39, "clause count exceeded bound:\n{out}");
    let offsets: Vec<_> = ["s26", "s0", "quench.bootstrap_constants_end", "s27", "s28", "s29"]
        .into_iter()
        .map(|tag| rodata.find(tag).unwrap())
        .collect();
    assert!(offsets.windows(2).all(|pair| pair[0] < pair[1]), "{out}");
}

#[test]
fn compile_boot_realm_precede_late_run_after_early_cap() {
    let order = format!("s0\n{START_END}\nr0\n{RUN_END}\nc0\n{COMPILE_END}\nb0\n{BOOT_END}\nz0\n");
    let hot = hot_ranks(&order);
    let bounds = PhaseBounds::from_hot(&hot);
    let count = 34;
    let names: Vec<String> = (0..count).map(|i| format!(".rodata.run{i}")).collect();
    let mut inputs: Vec<Input<'_>> = names
        .iter()
        .enumerate()
        .map(|(i, name)| Input { start: 0x1000 + i as u64 * 0x1000, size: 4096, name, owner: None })
        .collect();
    inputs.push(Input { start: 0x90000, size: 128, name: ".rodata.comp", owner: None });
    let mut ranks: Vec<Option<Rank>> =
        (0..count).map(|i| Some(Rank { hot: hot["r0"], depth: i as u32 })).collect();
    ranks.push(Some(Rank { hot: hot["c0"], depth: 0 }));
    let out = script(
        &inputs,
        &ranks,
        &unique_names(&inputs),
        bounds,
        &EarlySelectors::default(),
        EarlyAnchor::Inline,
    );
    let early = out.find(".rodata.run0").unwrap();
    let marker = out.find("*(.quench.bootstrap_constants_end)").unwrap();
    let comp = out.find(".rodata.comp").unwrap();
    let late = out.find(&format!(".rodata.run{}", count - 1)).unwrap();
    assert!(early < marker && marker < comp && comp < late, "{out}");
}

#[test]
fn start_marker_after_run_end_does_not_collapse_run_band() {
    let order = format!("r0\n{RUN_END}\nc0\n{COMPILE_END}\nb0\n{BOOT_END}\ns0\n{START_END}\n");
    let hot = hot_ranks(&order);
    let bounds = PhaseBounds::from_hot(&hot);
    assert!(matches!(bounds.band(hot["r0"]), Band::Run));
    assert!(matches!(bounds.band(hot["c0"]), Band::Compile));
    assert!(matches!(bounds.band(hot["b0"]), Band::Boot));
    assert!(matches!(bounds.band(hot["s0"]), Band::Realm));
}

#[test]
fn non_unique_sections_emit_deduplicated_owner_selectors() {
    let map = "\
          1000 1000 20 8 /build/libcore-1.rlib(core-1.rcgu.o):(.rodata)\n\
          1020 1020 20 8 /build/libcore-1.rlib(core-1.rcgu.o):(.rodata)\n\
          1040 1040 20 8 /build/main.o:(.data.rel.ro.local)\n\
          1060 1060 20 8 /build/other.o:(.data.rel.ro.local)\n";
    let inputs: Vec<_> = map.lines().filter_map(map_row).collect();
    let ranks = vec![Some(Rank { hot: 1, depth: 0 }), Some(Rank { hot: 5, depth: 0 }), Some(Rank { hot: 2, depth: 0 }), None];
    let bounds = PhaseBounds::from_hot(&HashMap::new());
    let out = script(
        &inputs,
        &ranks,
        &unique_names(&inputs),
        bounds,
        &EarlySelectors::default(),
        EarlyAnchor::Inline,
    );
    assert_eq!(out.matches("*libcore-1.rlib:core-1.rcgu.o(.rodata)").count(), 1, "{out}");
    assert_eq!(out.matches("*main.o(.data.rel.ro.local)").count(), 1, "{out}");
    assert!(!out.contains("*other.o(.data.rel.ro.local)"), "{out}");
}

#[test]
fn oversized_owner_qualified_section_stays_in_catch_all() {
    let map = "\
          1000 1000 1200 8 /build/huge.o:(.rodata)\n\
          2200 2200   40 8 /build/small.o:(.rodata)\n";
    let inputs: Vec<_> = map.lines().filter_map(map_row).collect();
    let ranks = vec![Some(Rank { hot: 1, depth: 0 }), Some(Rank { hot: 2, depth: 0 })];
    let bounds = PhaseBounds::from_hot(&HashMap::new());
    let out = script(
        &inputs,
        &ranks,
        &unique_names(&inputs),
        bounds,
        &EarlySelectors::default(),
        EarlyAnchor::Inline,
    );
    assert!(!out.contains("*huge.o(.rodata)"), "{out}");
    assert!(out.contains("*small.o(.rodata)"), "{out}");
}

#[test]
fn merged_constant_pools_never_emit_owner_selectors() {
    let map = "\
          1080 1080 10 1 /build/libcore-1.rlib(core-1.rcgu.o):(.rodata.str1.1)\n\
          1090 1090 10 1 /build/other.o:(.rodata.str1.1)\n\
          10a0 10a0 10 8 /build/main.o:(.rodata.cst8)\n\
          10b0 10b0 10 8 /build/other.o:(.rodata.cst8)\n";
    let inputs: Vec<_> = map.lines().filter_map(map_row).collect();
    let ranks = vec![Some(Rank { hot: 1, depth: 0 }), None, Some(Rank { hot: 1, depth: 0 }), None];
    let bounds = PhaseBounds::from_hot(&HashMap::new());
    let out = script(
        &inputs,
        &ranks,
        &unique_names(&inputs),
        bounds,
        &EarlySelectors::default(),
        EarlyAnchor::Inline,
    );
    assert!(!out.contains("*libcore-1.rlib:core-1.rcgu.o(.rodata.str1.1)"), "{out}");
    assert!(!out.contains("*main.o(.rodata.cst8)"), "{out}");
}

#[cfg(unix)]
fn publish_fixture(name: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "quench-publish-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&dir).unwrap();
    dir
}

#[cfg(unix)]
#[test]
fn publish_image_copies_multiple_odd_blocks_and_preserves_executable_mode() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let dir = publish_fixture("copy");
    let source = dir.join("source");
    let destination = dir.join("destination");
    let staging = dir.join("staging");
    let bytes: Vec<_> = (0usize..(2 * 64 * 1024 + 137))
        .map(|i| (i.wrapping_mul(31) >> 7) as u8)
        .collect();
    fs::write(&source, &bytes).unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o751)).unwrap();

    publish_image(&source, &destination, &staging).unwrap();

    assert_eq!(fs::read(&destination).unwrap(), bytes);
    assert_eq!(fs::metadata(&destination).unwrap().permissions().mode() & 0o777, 0o751);
    assert!(!staging.exists());
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn publish_image_failure_does_not_replace_destination() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let dir = publish_fixture("failure");
    let source = dir.join("missing");
    let destination = dir.join("destination");
    let staging = dir.join("staging");
    fs::write(&destination, b"original image").unwrap();
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o751)).unwrap();

    assert!(publish_image(&source, &destination, &staging).is_err());

    assert_eq!(fs::read(&destination).unwrap(), b"original image");
    assert_eq!(fs::metadata(&destination).unwrap().permissions().mode() & 0o777, 0o751);
    fs::remove_dir_all(dir).unwrap();
}
