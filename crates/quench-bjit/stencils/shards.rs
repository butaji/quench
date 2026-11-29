//! How `build.rs` shards the stencil compilation: the split of the generated row instances into
//! independent rustc invocations and the merge of their stencil tables. Pure data operations, so
//! the unit tests (compiled into `quench-bjit`'s test build) can check them without rustc.

/// The compile weight one shard holds at most, in row units. A unit is about 12k instructions of the row's IR once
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
/// (`CallFrame::NATIVE_CALLEES` and the facts beside it), 5.7k instructions inlined where the whole staged call path
/// was 1.28M; 16 of them took 3.3 s and 0.43 GB (Nov 29), so every call row fits one shard. A reload row weighs a
/// number row.
pub const DIRECT_CALL_WEIGHT: usize = 1;

/// The weight of one call row invocation (`build/call_rows.rs`).
pub fn call_weight(invocation: &str) -> usize {
    if invocation.starts_with("direct_row!") { DIRECT_CALL_WEIGHT } else { NUMBER_WEIGHT }
}

/// Most shard compilations running at once: four shards of `SHARD_WEIGHT` (near 10 GB together) fit a
/// 16 GB, 4-core machine beside the linker and the other crates cargo builds in parallel. LLVM is about 90%
/// of a shard's time (`-Z time-passes`), so the shards' codegen is what runs in parallel.
pub const MAX_WORKERS: usize = 4;

/// `items` in contiguous slices, each as long as its weights (`weight`) fit `SHARD_WEIGHT`, and
/// at least one item a slice; at least one slice, so the fixed rows always have a home.
pub fn split<T>(items: &[T], weight: impl Fn(&T) -> usize) -> Vec<&[T]> {
    let mut parts = Vec::new();
    let (mut start, mut held) = (0, 0);
    for (at, item) in items.iter().enumerate() {
        let cost = weight(item);
        if at > start && held + cost > SHARD_WEIGHT {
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
    shards.min(parallelism).min(MAX_WORKERS).max(1)
}

/// The rows (name, table entry) of every shard as one list sorted by name; a name two shards
/// both define is a build error.
pub fn merge<T: Ord>(shards: impl IntoIterator<Item = Vec<(String, T)>>) -> Vec<(String, T)> {
    let mut rows: Vec<(String, T)> = shards.into_iter().flatten().collect();
    rows.sort();
    if let Some((row, _)) = rows.iter().zip(rows.iter().skip(1)).find(|(row, next)| row.0 == next.0) {
        panic!("stencil {} is defined by two shards", row.0);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_lists_make_one_shard() {
        assert_eq!(split::<u8>(&[], |_| NUMBER_WEIGHT).len(), 1);
        assert_eq!(split(&[0u8; SHARD_WEIGHT], |_| NUMBER_WEIGHT).len(), 1);
        assert_eq!(split(&[0u8; SHARD_WEIGHT + 1], |_| NUMBER_WEIGHT).len(), 2);
    }

    #[test]
    fn split_is_contiguous_within_weight_and_complete() {
        let items: Vec<usize> = (0..SHARD_WEIGHT * 3 + 5).collect();
        let weight = |item: &usize| if item % 7 == 0 { ELEMENT_WEIGHT } else { NUMBER_WEIGHT };
        let parts = split(&items, weight);
        assert_eq!(parts.concat(), items);
        assert!(parts.iter().all(|part| part.iter().map(weight).sum::<usize>() <= SHARD_WEIGHT));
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
        assert_eq!(merged.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "d"]);
    }

    #[test]
    #[should_panic(expected = "defined by two shards")]
    fn merge_rejects_duplicate_names() {
        let row = |name: &str| (name.to_string(), String::new());
        merge([vec![row("a")], vec![row("a")]]);
    }
}
