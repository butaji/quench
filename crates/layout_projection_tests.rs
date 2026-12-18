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
    assert_eq!(inputs[0], Input { start: 0x100, size: 0x20, name: ".text.hot", early_owner: None });
}

#[test]
fn containment_finds_the_section_holding_an_address() {
    let inputs = map_inputs(MAP);
    assert_eq!(containing(&inputs, 0x104).map(|i| inputs[i].name), Some(".text.hot"));
    assert_eq!(containing(&inputs, 0x120), None);
    assert_eq!(containing(&inputs, 0x0), None);
}

#[test]
fn script_lists_unique_ranked_sections_and_keeps_the_catch_all() {
    let inputs = map_inputs(MAP);
    let index = |name: &str| inputs.iter().position(|input| input.name == name).unwrap();
    let mut ranks = vec![None; inputs.len()];
    ranks[index(".rodata..Lanon.1.0")] = Some(Rank { hot: 0, depth: 0 });
    ranks[index(".data.rel.ro..Lanon.2.0")] = Some(Rank { hot: 1, depth: 0 });
    ranks[index(".rodata.str1.1")] = Some(Rank { hot: 0, depth: 0 });
    let out = script(&inputs, &ranks, &unique_names(&inputs), PhaseBounds::from_hot(&HashMap::new()), "");
    assert!(out.starts_with("OVERWRITE_SECTIONS {\n.text : { *(.text .text.*) }"));
    assert!(out.contains(".data.rel.ro : { *(\n.data.rel.ro..Lanon.2.0\n) *(.data.rel.ro .data.rel.ro.*) }"));
    assert!(out.contains(".rodata : { *(\n.rodata..Lanon.1.0\n) *(.quench.bootstrap_constants_end) *(.rodata .rodata.*) }"));
    assert!(!out.contains("str1"));
}

#[test]
fn distinct_ranks_emit_separate_clauses() {
    let inputs = vec![
        Input { start: 0x100, size: 16, name: ".rodata.second", early_owner: None },
        Input { start: 0x200, size: 16, name: ".rodata.first", early_owner: None },
    ];
    let ranks = vec![Some(Rank { hot: 2, depth: 0 }), Some(Rank { hot: 0, depth: 0 })];
    let out = script(&inputs, &ranks, &unique_names(&inputs), PhaseBounds::from_hot(&HashMap::new()), "");
    let expected = "*(\n.rodata.first\n) *(\n.rodata.second\n) *(.quench.bootstrap_constants_end) *(.rodata .rodata.*)";
    assert!(out.contains(expected), "unexpected script:\n{out}");
}

#[test]
fn large_sections_trail_small_sections_and_merged_constants() {
    let inputs = vec![
        Input { start: 0x100, size: FAULT_AROUND_BYTES, name: ".rodata.big", early_owner: None },
        Input { start: 0x20000, size: 32, name: ".rodata.small", early_owner: None },
    ];
    let ranks = vec![Some(Rank { hot: 0, depth: 0 }), Some(Rank { hot: 5, depth: 0 })];
    let out = script(&inputs, &ranks, &unique_names(&inputs), PhaseBounds::from_hot(&HashMap::new()), "");
    let expected = format!("*(\n.rodata.small\n) {MERGED_CONSTANTS} *(.quench.bootstrap_constants_end) *(\n.rodata.big\n) *(.rodata .rodata.*)");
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
        .map(|(i, name)| Input { start: 0x1000 + i as u64 * 0x2000, size: 4096, name, early_owner: None })
        .collect();
    inputs.push(Input { start: 0x90000, size: 512, name: ".rodata.extra", early_owner: None });
    let mut ranks: Vec<Option<Rank>> = (0..26).map(|i| Some(Rank { hot: hot["r0"], depth: i })).collect();
    for key in ["s0", "c0", "b0", "z0", "r1"] {
        ranks.push(Some(Rank { hot: hot[key], depth: 0 }));
    }
    (inputs, ranks)
}

#[test]
fn bootstrap_constant_marker_is_emitted_once_before_the_catch_all_without_large_inputs() {
    let out = script(&[], &[], &HashSet::new(), PhaseBounds::from_hot(&HashMap::new()), "");
    assert_eq!(out.matches("*(.quench.bootstrap_constants_end)").count(), 1, "{out}");
    let marker = out.find("*(.quench.bootstrap_constants_end)").unwrap();
    let catch_all = out.find("*(.rodata .rodata.*)").unwrap();
    assert!(marker < catch_all, "marker must be assigned before the catch-all:\n{out}");
}

#[test]
fn selected_early_owner_moves_constants_before_the_remaining_rodata() {
    let out = script(
        &[],
        &[],
        &HashSet::new(),
        PhaseBounds::from_hot(&HashMap::new()),
        "*libc.a:startup.o(.rodata .rodata.*)",
    );
    let early = out.find("SECTIONS { .quench.early : {").unwrap();
    let rodata = out.find("SECTIONS {\n.rodata : {").unwrap();
    let overwrite = out.find("OVERWRITE_SECTIONS {").unwrap();
    assert!(early < rodata && rodata < overwrite, "unexpected section order:\n{out}");
    assert!(out.contains("*libc.a:startup.o(.rodata .rodata.*)"));
    assert!(out.contains("} INSERT BEFORE .gcc_except_table;"));
    assert!(out.contains("} INSERT AFTER .eh_frame;"));
    assert!(out.contains(".text : { *(.text .text.*) }"));
    assert!(out.contains(".data.rel.ro : {"));
    assert_eq!(out.matches("*(.quench.bootstrap_constants_end)").count(), 1);
}

#[test]
fn phase_and_run_budgets_split_large_ranked_sets() {
    let order = format!("s0\n{START_END}\nr0\nr1\n{RUN_END}\nc0\n{COMPILE_END}\nb0\n{BOOT_END}\nz0\n");
    let bounds = PhaseBounds::from_hot(&hot_ranks(&order));
    let names: Vec<String> = (0..30).map(|i| format!(".rodata.s{i}")).collect();
    let hot = hot_ranks(&order);
    let (inputs, ranks) = budget_fixture(&names, &hot);
    let out = script(&inputs, &ranks, &unique_names(&inputs), bounds, "");
    let (_, rodata) = out.split_once("\n.rodata :").unwrap();
    assert!(rodata.matches("*(").count() >= 15, "expected phase + run buckets:\n{out}");
    assert!(rodata.matches("*(").count() <= 38, "clause count exceeded bound:\n{out}");
    let offsets: Vec<_> = ["s26", "s0", "s27", "s28", "s29"]
        .into_iter()
        .map(|tag| rodata.find(&format!(".rodata.{tag}")).unwrap())
        .collect();
    assert!(offsets.windows(2).all(|pair| pair[0] < pair[1]));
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
