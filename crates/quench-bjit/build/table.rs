//! The stencil table's rows: each shard's rows checked and laid out, and the library source that holds them.

use super::*;
use std::collections::hash_map::Entry;
use std::io::Write;

/// The rows of one shard's object as (name, table entry), each checked, laid out hot part first where the
/// target's layout pass handles the row (`layout`), with what `checks` counted.
pub(super) fn stencil_rows<'data>(
    target: StencilTarget,
    objects: impl Iterator<Item = &'data [u8]>,
) -> (Rows, Counts) {
    let arch = target.arch();
    let mut counts = Counts::default();
    let mut buffer = Default::default();
    let mut rows = Vec::new();
    for data in objects {
        target.visit_rows(data, |row| {
            // A row that fails a check is recorded (`FAILED_ROWS`) and the shard goes on with the next.
            let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                checked_row(arch, &row, &mut counts, &mut buffer)
            }));
            match checked {
                Ok(entry) => rows.push((row.name, entry)),
                Err(failure) => {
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
                }
            }
        });
    }
    (rows, counts)
}

/// The rows that failed a check, across every shard (`stencil_rows`).
pub(super) static FAILED_ROWS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Copy the original bytes only if layout did not produce a replacement.
fn checked_row(
    arch: Arch,
    row: &ObjectRow<'_, '_>,
    counts: &mut Counts,
    buffer: &mut layout::Scratch,
) -> TableRow {
    let decoded = transfer::Instructions::read(arch, row.code, buffer);
    let (relocs, eligible) = relocations(&decoded, row);
    let is_row = arch == Arch::X86_64 && checks::is_row(&row.name);
    let laid = match decoded {
        transfer::Instructions::X86(row) if is_row && eligible => row.reorder(&relocs),
        _ => None,
    };
    let entry = laid.unwrap_or_else(|| TableRow {
        code: row.code.to_vec(),
        hot_len: row.code.len(),
        relocs,
    });
    if is_row {
        entry.count(counts, 1);
    }
    entry
}

impl TableRow {
    pub(super) fn count(&self, counts: &mut Counts, names: usize) {
        if checks::has_stack_frame(&self.code) {
            counts.framed += names;
        }
        if !checks::ends_in_continuation(&self.code[..self.hot_len], &self.relocs) {
            counts.unchained += names;
        }
    }

    /// Match the field order and width of the runtime index.
    fn write_index(
        &self,
        index: &mut columns::Writer,
        name: &str,
        name_len: usize,
        start: usize,
        reloc_count: usize,
    ) -> std::io::Result<()> {
        let fields = [
            name_len,
            name.len(),
            start,
            self.code.len(),
            self.hot_len,
            reloc_count,
            self.relocs.len(),
        ];
        let bytes = fields.map(|v| {
            u32::try_from(v)
                .expect("a stencil table field past u32")
                .to_le_bytes()
        });
        index.write_all(bytes.as_flattened())
    }

    /// The relocation column uses the little-endian layout read by RawLibrary.
    fn write_relocs(&self, out: &mut columns::Writer) -> std::io::Result<()> {
        for &(offset, class, index, addend) in &self.relocs {
            let [lo, hi] = offset.to_le_bytes();
            let [a, b, c, d] = addend.to_le_bytes();
            out.write_all(&[lo, hi, class, index, a, b, c, d])?;
        }
        Ok(())
    }
}

/// Write each column in row order. Only the first occurrence of each
/// distinct code slice occupies space in the code column.
pub(super) fn write_rows(
    rows: &[NamedRow<'_>],
    [index, names, code, relocs]: &mut [columns::Writer; columns::COLUMNS.len()],
    sizes: &mut columns::Writer,
) -> std::io::Result<()> {
    let mut placed = rustc_hash::FxHashMap::default();
    placed.reserve(rows.len());
    let (mut name_len, mut code_len, mut reloc_count) = (0, 0, 0);
    for (name, row) in rows {
        let start = match placed.entry(row.code.as_slice()) {
            Entry::Occupied(entry) => *entry.get(),
            Entry::Vacant(entry) => {
                code.write_all(&row.code)?;
                let start = *entry.insert(code_len);
                code_len += row.code.len();
                start
            }
        };
        row.write_index(index, name, name_len, start, reloc_count)?;
        names.write_all(name.as_bytes())?;
        name_len += name.len();
        row.write_relocs(relocs)?;
        reloc_count += row.relocs.len();
        writeln!(sizes, "{name} {} {}", row.hot_len, row.code.len())?;
    }
    Ok(())
}

/// A second unconditional NEXT rules out placement before building any ops.
/// A conditional NEXT does not end a run. Unsorted or repeated offsets
/// retain the full layout path, which groups fields by instruction first.
fn relocations(decoded: &transfer::Instructions, row: &ObjectRow<'_, '_>) -> (Vec<layout::Reloc>, bool) {
    check_no_return(decoded, &row.name);
    check_call(decoded, &row.name);
    let mut cursor = decoded.fields();
    let mut has_moves = false;
    let mut runs = 0;
    let mut fields = Vec::with_capacity(row.relocs.len());
    for reloc in row.relocs {
        let (encoding, index, flow) = match hole(&row.name, &reloc.symbol, reloc.class) {
            Hole::Value(index) => {
                has_moves |= reloc.class >= MOVW;
                check_value_field(&mut cursor, &row.name, reloc.offset, reloc.class);
                (reloc.class, index, None)
            }
            Hole::Transfer(encoding, index) => {
                let flow = check_transfer(&mut cursor, row, reloc.offset, reloc.class);
                (encoding, index, flow)
            }
        };
        let field = (
            u16::try_from(reloc.offset).expect("a stencil under 64 KiB"),
            encoding,
            u8::try_from(index).expect("a small hole index"),
            i32::try_from(reloc.addend).expect("a small addend"),
        );
        if flow.is_some_and(|f| layout::continuation(f, std::slice::from_ref(&field))) {
            runs += 1;
        }
        fields.push(field);
    }
    if has_moves {
        check_movw_groups(row);
    }
    let eligible = runs <= 1 || !fields.is_sorted_by(|a, b| a.0 < b.0);
    (fields, eligible)
}

/// A 64-bit value hole is patched in four 16-bit groups: every hole the row names has all four,
/// the same number of times, or a patch would leave part of its value as the object's zeros.
fn check_movw_groups(row: &ObjectRow<'_, '_>) {
    for (symbol, counts) in movw_groups(row) {
        assert!(
            counts.iter().all(|n| *n == counts[0]),
            "stencil {}: hole {symbol} lacks a movz/movk group: {counts:?}",
            row.name
        );
    }
}

/// Group all move-wide relocations by symbol in symbol order.
fn movw_groups<'row>(row: &'row ObjectRow<'_, '_>) -> Vec<(&'row str, [usize; MOVW_GROUPS as usize])> {
    let mut groups: supernodes::Groups<&'row str, [usize; MOVW_GROUPS as usize]> =
        supernodes::Groups::with_capacity(0);
    for ObjectReloc { symbol, class, .. } in row.relocs.iter().filter(|r| r.class >= MOVW) {
        groups.get_or_default(symbol.as_ref())[usize::from(class - MOVW)] += 1;
    }
    groups.into_entries()
}

/// The suffix a hole's symbol carries where a branch names it (`stencils/call_rows.rs`).
pub(super) const HOLE_BRANCH_SUFFIX: &str = "_BRANCH";

/// Only a transfer can change encoding between the object and the table.
enum Hole {
    Value(u32),
    Transfer(u8, u32),
}

/// The encoding and hole index of a relocation. Value hole `HOLE_V<n>` is index n; `HOLE_NEXT` 0, `HOLE_TAKEN` 1,
/// `HOLE_EXIT<k>` 2 + k (the successor indexes of `quench_bjit`).
fn hole(row: &str, symbol: &str, class: u8) -> Hole {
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
            return Hole::Transfer(
                class::CALL26,
                number(&value[1..value.len() - HOLE_BRANCH_SUFFIX.len()]),
            );
        }
        (false, value) if value.starts_with('V') => return Hole::Value(number(&value[1..])),
        _ => panic!("stencil {row}: hole {symbol} used in the wrong way"),
    };
    Hole::Transfer(class, index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arm_helper_is_checked_as_a_branch_and_emitted_as_a_call() {
        let code = 0x9400_0000u32.to_le_bytes();
        let row = ObjectRow {
            code: &code,
            name: format!("{}test", checks::CALL_ROW_PREFIX),
            relocs: &[ObjectReloc {
                offset: 0,
                symbol: "HOLE_V1_BRANCH".into(),
                class: class::BRANCH26,
                addend: 0,
            }],
        };
        let (fields, _) = relocations(&transfer::Instructions::Arm(&code), &row);
        assert_eq!(fields, [(0, class::CALL26, 1, 0)]);
    }

    #[test]
    fn move_wide_groups_count_interleaved_repeated_symbols_in_sorted_order() {
        let code = 0xd280_0000u32.to_le_bytes();
        let relocs = [
            ("HOLE_V2", MOVW + 2),
            ("HOLE_V1", MOVW),
            ("HOLE_V2", MOVW),
            ("HOLE_V1", MOVW + 1),
            ("HOLE_V2", MOVW + 3),
            ("HOLE_V1", MOVW + 2),
            ("HOLE_V1", MOVW + 3),
            ("HOLE_V2", MOVW + 1),
            ("HOLE_V1", MOVW),
            ("HOLE_V2", MOVW + 2),
            ("HOLE_V1", MOVW + 1),
            ("HOLE_V2", MOVW + 3),
        ]
        .map(|(symbol, class)| ObjectReloc {
            offset: 0,
            symbol: symbol.into(),
            class,
            addend: 0,
        });
        let row = ObjectRow { code: &code, name: "test".into(), relocs: &relocs };
        assert_eq!(
            movw_groups(&row),
            [("HOLE_V1", [2, 2, 1, 1]), ("HOLE_V2", [1, 1, 2, 2])]
        );
    }

    #[test]
    #[should_panic(expected = "hole HOLE_V1 lacks a movz/movk group")]
    fn move_wide_group_failures_remain_symbol_sorted() {
        let code = 0xd280_0000u32.to_le_bytes();
        let relocs = ["HOLE_V2", "HOLE_V1"].map(|symbol| ObjectReloc {
            offset: 0,
            symbol: symbol.into(),
            class: MOVW,
            addend: 0,
        });
        let row = ObjectRow { code: &code, name: "test".into(), relocs: &relocs };
        check_movw_groups(&row);
    }

    #[test]
    #[should_panic(expected = "lacks a movz/movk group")]
    fn arm_value_needs_every_move_group() {
        let code = 0xd280_0000u32.to_le_bytes();
        let row = ObjectRow {
            code: &code,
            name: "test".into(),
            relocs: &[ObjectReloc {
                offset: 0,
                symbol: "HOLE_V1".into(),
                class: MOVW,
                addend: 0,
            }],
        };
        relocations(&transfer::Instructions::Arm(&code), &row);
    }

    fn eligible(code: &[u8], offsets: &[usize]) -> bool {
        let relocs: Vec<_> = offsets
            .iter()
            .map(|&offset| ObjectReloc {
                offset,
                symbol: "HOLE_NEXT".into(),
                class: class::REL32,
                addend: -(class::REL32_BYTES as i64),
            })
            .collect();
        let row = ObjectRow { code, name: "test".into(), relocs: &relocs };
        let mut buffer = Default::default();
        let decoded = transfer::Instructions::read(Arch::X86_64, code, &mut buffer);
        relocations(&decoded, &row).1
    }

    #[test]
    fn only_distinct_unconditional_next_runs_preclude_layout_early() {
        let jump = [class::JMP_REL32, 0, 0, 0, 0];
        let two = [jump, jump].concat();
        assert!(!eligible(&two, &[1, 6]));
        assert!(eligible(&two, &[6, 1]));
        assert!(eligible(&jump, &[1, 1]));
        let conditional = [0x0f, 0x84, 0, 0, 0, 0];
        assert!(eligible(&[&conditional[..], &jump].concat(), &[2, 7]));
    }

    #[test]
    #[should_panic(expected = "not a jump")]
    fn a_second_next_never_suppresses_later_checks() {
        let jump = [class::JMP_REL32, 0, 0, 0, 0];
        eligible(&[jump, jump, [0x90; 5]].concat(), &[1, 6, 11]);
    }
}
