//! The stencil table's rows: each shard's rows checked and laid out, and the library source that holds them.

use super::*;

/// The rows of one shard's object as (name, table entry), each checked, laid out hot part first where the
/// target's layout pass handles the row (`layout`), with what `checks` counted.
pub(super) fn stencil_rows(arch: Arch, rows: Vec<ObjectRow>) -> (Rows, Counts) {
    let mut counts = Counts::default();
    let rows = rows
        .iter()
        .filter_map(|row| {
            // A row that fails a check is recorded (`FAILED_ROWS`) and the shard goes on with the next.
            let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                checked_row(arch, row, &mut counts)
            }));
            checked
                .map_err(|failure| {
                    let message = failure
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| {
                            failure
                                .downcast_ref::<&str>()
                                .map(|text| (*text).to_owned())
                        })
                        .unwrap_or_else(|| format!("stencil {}: a check failed", row.name));
                    FAILED_ROWS.lock().unwrap().push(message);
                })
                .ok()
        })
        .collect();
    (rows, counts)
}

/// The rows that failed a check, across every shard (`stencil_rows`).
pub(super) static FAILED_ROWS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// One row as (name, table entry), checked; adds to `counts` what `checks` counted.
pub(super) fn checked_row(arch: Arch, row: &ObjectRow, counts: &mut Counts) -> (String, TableRow) {
    check_no_return(arch, &row.name, &row.code);
    check_call(arch, &row.name, &row.code);
    let relocs = relocations(arch, row);
    let is_row = arch == Arch::X86_64 && checks::is_row(&row.name);
    let laid = if is_row {
        layout::reorder(&row.code, &relocs)
    } else {
        None
    };
    let (code, relocs, hot_len) = laid.map_or_else(
        || (row.code.clone(), relocs, row.code.len()),
        |l| (l.code, l.relocs, l.hot_len),
    );
    counts.framed += usize::from(is_row && checks::has_stack_frame(&code));
    counts.unchained +=
        usize::from(is_row && !checks::ends_in_continuation(&code[..hot_len], &relocs));
    (
        row.name.clone(),
        TableRow {
            code,
            hot_len,
            relocs,
        },
    )
}

/// The rows packed into the byte tables `library_source` writes, in order: the index, the names,
/// the code and the relocations. Rows with the same code bytes share them.
fn pack_rows(rows: &[(String, TableRow)]) -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
    let (mut index, mut names, mut code, mut relocs) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut placed = std::collections::HashMap::new();
    for (name, row) in rows {
        // Rows with the same code bytes share them.
        let start = *placed.entry(row.code.as_slice()).or_insert_with(|| {
            code.extend_from_slice(&row.code);
            code.len() - row.code.len()
        });
        let fields = [
            names.len(),
            name.len(),
            start,
            row.code.len(),
            row.hot_len,
            relocs.len() / RELOC_ENTRY_BYTES,
            row.relocs.len(),
        ];
        index.extend(fields.into_iter().flat_map(|field| {
            u32::try_from(field)
                .expect("a stencil table field past u32")
                .to_le_bytes()
        }));
        names.extend_from_slice(name.as_bytes());
        for &(offset, class, at, addend) in &row.relocs {
            relocs.extend(
                offset
                    .to_le_bytes()
                    .into_iter()
                    .chain([class, at])
                    .chain(addend.to_le_bytes()),
            );
        }
    }
    (index, names, code, relocs)
}

/// The static `RawLibrary` named `table`: what `checks` counted over its rows, and the rows as files of bytes in
/// `out` that rustc reads as they are (`include_bytes!`, the layout `quench_bjit::rustc::RawLibrary` reads). As Rust
/// literals the table was ~47 MB of source with two pointers a row, ~25 s of writing and compiling on every
/// stencil edit.
pub(super) fn library_source(
    out: &Path,
    table: &str,
    counts: Counts,
    rows: &[(String, TableRow)],
) -> String {
    let (index, names, code, relocs) = pack_rows(rows);
    let part = |what: &str, bytes: &[u8]| {
        let file = out.join(format!("stencils_{table}_{what}.bin"));
        fs::write(&file, bytes).unwrap();
        format!("{what}: include_bytes!({file:?})")
    };
    let parts = [
        part("index", &index),
        part("names", &names),
        part("code", &code),
        part("relocs", &relocs),
    ]
    .join(", ");
    let Counts { framed, unchained } = counts;
    format!(
        "pub(crate) static {table}: RawLibrary = RawLibrary {{ stencils_with_stack_frame: {framed}, stencils_not_ending_in_continuation: {unchained}, {parts} }};\n"
    )
}

/// The relocations of one row as (offset, class, index, addend).
pub(super) fn relocations(arch: Arch, row: &ObjectRow) -> Vec<(u16, u8, u8, i32)> {
    check_movw_groups(row);
    row.relocs
        .iter()
        .map(|reloc| {
            let (encoding, index) = hole(&row.name, &reloc.symbol, reloc.class);
            if is_successor(reloc.class) {
                check_transfer(arch, &row.name, &row.code, reloc.offset, reloc.class);
            }
            check_value_field(arch, &row.name, &row.code, reloc.offset, reloc.class);
            (
                u16::try_from(reloc.offset).expect("a stencil under 64 KiB"),
                encoding,
                u8::try_from(index).expect("a small hole index"),
                i32::try_from(reloc.addend).expect("a small addend"),
            )
        })
        .collect()
}

/// A 64-bit value hole is patched in four 16-bit groups: every hole the row names has all four,
/// the same number of times, or a patch would leave part of its value as the object's zeros.
pub(super) fn check_movw_groups(row: &ObjectRow) {
    let mut groups: BTreeMap<&str, [usize; MOVW_GROUPS as usize]> = BTreeMap::new();
    for ObjectReloc { symbol, class, .. } in row.relocs.iter().filter(|r| r.class >= MOVW) {
        groups.entry(symbol).or_default()[usize::from(class - MOVW)] += 1;
    }
    for (symbol, counts) in groups {
        assert!(
            counts.iter().all(|n| *n == counts[0]),
            "stencil {}: hole {symbol} lacks a movz/movk group: {counts:?}",
            row.name
        );
    }
}

/// The suffix a hole's symbol carries where a branch names it (`stencils/call_rows.rs`).
pub(super) const HOLE_BRANCH_SUFFIX: &str = "_BRANCH";

/// The encoding and hole index of a relocation. Value hole `HOLE_V<n>` is index n; `HOLE_NEXT` 0, `HOLE_TAKEN` 1,
/// `HOLE_EXIT<k>` 2 + k (the successor indexes of `quench_bjit`).
fn hole(row: &str, symbol: &str, class: u8) -> (u8, u32) {
    let rest = symbol
        .strip_prefix("HOLE_")
        .unwrap_or_else(|| panic!("stencil {row}: relocation against {symbol}, not a hole"));
    let number = |digits: &str| {
        digits
            .parse::<u32>()
            .unwrap_or_else(|_| panic!("stencil {row}: bad hole {symbol}"))
    };
    let index = match (is_successor(class), rest) {
        (true, "NEXT") => NEXT,
        (true, "TAKEN") => TAKEN,
        (true, exit) if exit.starts_with("EXIT") => EXIT_BASE + number(&exit[EXIT_PREFIX..]),
        // A value hole named by a branch: the Apple AArch64 helper site, which the image links to
        // the helper (`Reloc::Arm64Call`) instead of writing an address word into text. Its symbol
        // carries the suffix, so no definition of the hole's own name can leave an addend in the
        // branch (ld64 refuses a B/BL with one).
        (true, value) if value.starts_with('V') && value.ends_with(HOLE_BRANCH_SUFFIX) => {
            assert_eq!(class, class::BRANCH26);
            return (
                class::CALL26,
                number(&value[1..value.len() - HOLE_BRANCH_SUFFIX.len()]),
            );
        }
        (false, value) if value.starts_with('V') => number(&value[1..]),
        _ => panic!("stencil {row}: hole {symbol} used in the wrong way"),
    };
    (class, index)
}

/// The table of a target without stencils: the watched triggers, and every variant's table empty.
pub(super) fn write_empty_table(out: &Path, table: &Path) {
    watch(&sources::watched(manifest_dir()));
    fs::write(
        table,
        VARIANTS
            .map(|(name, _)| library_source(out, name, Counts::default(), &[]))
            .concat(),
    )
    .unwrap();
}
