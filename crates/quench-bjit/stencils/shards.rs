//! How `build.rs` shards the stencil compilation: the split of the generated row instances into
//! independent rustc invocations and the merge of their stencil tables. Pure data operations, so
//! the unit tests (compiled into `quench-bjit`'s test build) can check them without rustc.

/// The initial packing budget in row units. Oversized units stand alone and the planner can pair indexed batches.
/// A unit is about 12k instructions of the row's IR once
/// LLVM's always-inliner has copied its staged step in (before any pass folds it), which is what a shard's LLVM time
/// follows across every kind: about 0.85 s per million such instructions, so a unit is about 10 ms (Nov 29, clean
/// build: 1024 bitwise rows at 38k each took 25 s, 2048 arithmetic rows at 15k 18 to 31 s, 1263 rows mostly compares
/// at 46k 52 s). Beside that every shard pays rustc's fixed cost twice (its front end for the key's IR, then for the
/// compile: 3 to 7 s each), which was most of the build's 34 typed element shards of 109 rows. A shard of 2500 units
/// holds about 30M instructions and peaks near 2.5 GB, so `MAX_WORKERS` of them fit together.
pub const SHARD_WEIGHT: usize = 2500;

/// The weights of a row's kind, in units (`SHARD_WEIGHT`), from its inlined IR (`build.rs` `instances` names the
/// kinds): an arithmetic, copy, control or Math Number row is about 14k to 18k (one unit), a bitwise row 38k
/// (three), a compare or bit test 46k (four); most heap rows 1k to 11k (one), a plain index read or store 21k to 23k
/// (two); a typed element read or store 43k to 60k (five); a site or this store 92k (eight); an IC set 183k (fifteen);
/// and a row that runs a property read through the IC op interpreter (a field, held, IC get or IC holder get) 661k
/// (55), since every op's handler is inlined before the row's ops fold them away.
pub const NUMBER_WEIGHT: usize = 1;
pub const BITWISE_WEIGHT: usize = 3;
pub const COMPARE_WEIGHT: usize = 4;
pub const HEAP_WEIGHT: usize = 1;
pub const INDEX_WEIGHT: usize = 2;
pub const ELEMENT_WEIGHT: usize = 5;
pub const SITE_STORE_WEIGHT: usize = 8;
pub const IC_SET_WEIGHT: usize = 15;
pub const FIELD_READ_WEIGHT: usize = 55;

/// A direct call row (`direct_row!`): its frame's facts leave only the script call path in its IR
/// (`CallFrame::CALL_FORMS` and the facts beside it), 5.7k instructions inlined where the whole staged call path
/// was 1.28M; 16 of them took 3.3 s and 0.43 GB (Nov 29), so every call row fits one shard. A reload row weighs a
/// number row.
pub const DIRECT_CALL_WEIGHT: usize = 1;

/// Most shard compilations running at once: four shards of `SHARD_WEIGHT` (near 10 GB together) fit a
/// 16 GB, 4-core machine beside the linker and the other crates cargo builds in parallel. LLVM is about 90%
/// of a shard's time (`-Z time-passes`), so the shards' codegen is what runs in parallel.
pub const MAX_WORKERS: usize = 4;

/// Upper bound on a codegen unit in unit weights. The x86-64 ELF numeric and indexed layouts subdivide
/// these units after shard packing, without changing the shard inputs. A unit is the LLVM module its rows
/// are optimized in together: LLVM's interprocedural passes read the whole module (IPSCCP gives a shared helper's
/// arguments the ranges of every call site, and the inliner's bonus for a helper's last call counts its callers), so
/// a row's machine code depends on the rows beside it in its module. Units are cut from the library's row order by
/// these fixed weights alone, never by the shard weights below, so a row's code is a function of the library: moving
/// shard weights moves whole units between rustc processes and leaves every row byte-identical (regrouping shards
/// with the rows in one module per shard lengthened 45 Float64Array store rows, Nov 29). The values are the shard
/// split of v2-merged 5817bc1524, whose rows every later build reproduces; changing them changes stencils, which
/// `tools/stencil-size-gate.py` checks row by row.
pub const UNIT_WEIGHT: usize = 1536;

/// The unit weights of a row's kind (`UNIT_WEIGHT`): a number row 1, a plain index read or store 2, any other heap
/// row 8, a typed element read or store 14, a direct call row 96 (a supernode weighs its rows together).
pub const UNIT_NUMBER: usize = 1;
pub const UNIT_INDEX: usize = 2;
pub const UNIT_HEAP: usize = 8;
pub const UNIT_ELEMENT: usize = 14;
pub const UNIT_DIRECT_CALL: usize = 96;

/// `items` in codegen units: contiguous slices whose unit weights (`weight`) fit `UNIT_WEIGHT` (`fit`).
pub fn units<T>(items: &[T], weight: impl Fn(&T) -> usize) -> Vec<&[T]> {
    fit(items, weight, UNIT_WEIGHT)
}

/// `units` in shards: contiguous runs of whole units whose compile weights (`weight`, summed over each unit's rows)
/// fit `SHARD_WEIGHT`, at least one unit a shard.
pub fn split<'a, T>(units: &[&'a [T]], weight: impl Fn(&T) -> usize) -> Vec<Vec<&'a [T]>> {
    fit(units, |unit| unit.iter().map(&weight).sum(), SHARD_WEIGHT)
        .into_iter()
        .map(<[&[T]]>::to_vec)
        .collect()
}

/// `items` in contiguous slices, each as long as its weights (`weight`) fit `budget`, and
/// at least one item a slice; at least one slice, so the fixed rows always have a home.
fn fit<T>(items: &[T], weight: impl Fn(&T) -> usize, budget: usize) -> Vec<&[T]> {
    let mut parts = Vec::new();
    let (mut start, mut held) = (0, 0);
    for (at, item) in items.iter().enumerate() {
        let cost = weight(item);
        if at > start && held + cost > budget {
            parts.push(&items[start..at]);
            (start, held) = (at, 0);
        }
        held += cost;
    }
    if start < items.len() || parts.is_empty() {
        parts.push(&items[start..]);
    }
    parts
}

/// The rustc processes to run at once over `shards` shards on `parallelism` cores.
pub fn workers(shards: usize, parallelism: usize) -> usize {
    shards.min(parallelism).clamp(1, MAX_WORKERS)
}

/// The rows (name, table entry) of every shard as one list sorted by name; a name two shards
/// both define is a build error.
pub fn merge<T>(shards: impl IntoIterator<Item = Vec<(String, T)>>) -> Vec<(String, T)> {
    let shards: Vec<_> = shards.into_iter().collect();
    let mut rows = Vec::with_capacity(shards.iter().map(Vec::len).sum());
    for shard in shards {
        rows.extend(shard);
    }
    rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    for [row, next] in rows.array_windows() {
        assert!(
            row.0 != next.0,
            "stencil {} is defined by two shards",
            row.0
        );
    }
    rows
}

/// The head of a shard's object pack (`pack`): rustc writes a shard as one object per codegen unit, one row each.
pub const PACK_MAGIC: &[u8; 8] = b"QSTPACK1";

/// The objects of one shard as one file: `PACK_MAGIC`, then each object's length (u64, little-endian) and bytes.
pub fn pack(
    mut out: impl std::io::Write,
    objects: impl IntoIterator<Item = (u64, impl std::io::Read)>,
) -> std::io::Result<()> {
    out.write_all(PACK_MAGIC)?;
    for (len, mut object) in objects {
        out.write_all(&len.to_le_bytes())?;
        if std::io::copy(&mut object, &mut out)? != len {
            return Err(std::io::Error::other(
                "stencil object changed length during packing",
            ));
        }
    }
    Ok(())
}

/// Each object borrows its bytes in place. An unframed file is one object.
pub fn unpack(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let (raw, mut rest) = match data.strip_prefix(PACK_MAGIC.as_slice()) {
        Some(bytes) => (None, bytes),
        None => (Some(data), &[][..]),
    };
    raw.into_iter().chain(std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let (len, tail) = rest.split_first_chunk().expect("stencil object length");
        let len = usize::try_from(u64::from_le_bytes(*len)).expect("stencil object size");
        let (object, tail) = tail.split_at(len);
        rest = tail;
        Some(object)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_lists_make_one_shard() {
        assert_eq!(units::<u8>(&[], |_| UNIT_NUMBER).len(), 1);
        assert_eq!(units(&[0u8; UNIT_WEIGHT], |_| UNIT_NUMBER).len(), 1);
        assert_eq!(units(&[0u8; UNIT_WEIGHT + 1], |_| UNIT_NUMBER).len(), 2);
        assert_eq!(
            split::<u8>(&units(&[], |_| UNIT_NUMBER), |_| NUMBER_WEIGHT).len(),
            1
        );
    }

    #[test]
    fn units_and_shards_are_contiguous_within_weight_and_complete() {
        let items: Vec<usize> = (0..SHARD_WEIGHT * 3 + 5).collect();
        let weight = |item: &usize| {
            if item.is_multiple_of(7) {
                ELEMENT_WEIGHT
            } else {
                NUMBER_WEIGHT
            }
        };
        let unit_weight = |item: &usize| {
            if item.is_multiple_of(7) {
                UNIT_ELEMENT
            } else {
                UNIT_NUMBER
            }
        };
        let cut = units(&items, unit_weight);
        assert_eq!(cut.concat(), items);
        assert!(
            cut.iter()
                .all(|unit| unit.iter().map(unit_weight).sum::<usize>() <= UNIT_WEIGHT)
        );
        let shards = split(&cut, weight);
        assert_eq!(shards.concat(), cut, "a shard holds whole units, in order");
        assert!(shards.iter().all(|shard| {
            shard.len() == 1
                || shard
                    .iter()
                    .flat_map(|unit| unit.iter())
                    .map(weight)
                    .sum::<usize>()
                    <= SHARD_WEIGHT
        }));
    }

    #[test]
    fn workers_are_bounded() {
        assert_eq!(workers(2, 64), 2);
        assert_eq!(workers(100, 64), MAX_WORKERS);
        assert_eq!(workers(100, 2), 2);
        assert_eq!(workers(1, 0), 1);
    }

    #[test]
    fn merge_sorts_across_shards() {
        let row = |name: &str| (name.to_string(), String::new());
        let merged = merge([vec![row("b"), row("d")], vec![row("a"), row("c")]]);
        assert_eq!(
            merged.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c", "d"]
        );
    }

    #[test]
    fn packs_round_trip() {
        let objects = [b"one".as_slice(), &[], b"three"];
        let mut bytes = Vec::new();
        pack(&mut bytes, objects.map(|b| (b.len() as u64, b))).unwrap();
        assert!(unpack(&bytes).eq(objects));
        assert!(unpack(b"\x7fELF").eq([b"\x7fELF".as_slice()]));
        assert!(unpack(PACK_MAGIC).next().is_none());
    }

    #[test]
    #[should_panic(expected = "stencil object length")]
    fn incomplete_length_is_not_an_empty_pack() {
        let bytes = [PACK_MAGIC.as_slice(), &[1]].concat();
        let _ = unpack(&bytes).next();
    }

    #[test]
    fn wrong_object_length_fails_before_publication() {
        for len in [2, 4] {
            assert!(pack(Vec::new(), [(len, b"abc".as_slice())]).is_err());
        }
    }

    #[test]
    #[should_panic(expected = "defined by two shards")]
    fn merge_rejects_duplicate_names() {
        let row = |name: &str| (name.to_string(), String::new());
        merge([vec![row("a")], vec![row("a")]]);
    }
}
