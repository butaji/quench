//! The dump a run's `finish` keeps: the words its dumps share, and the ones only it changed.

use super::*;

/// Keeps of a dumping run's `raw` dump (`write`) the statics and thread-locals `keep` names
/// (address ranges; thread-local ones as distances below the thread pointer) whose words the
/// run changed from the image's initial bytes (`initial`, the file's view of an address), and
/// refusing a dump any of whose words points into the dumping process's own memory (its
/// stack, its C library heap, its vDSO, files it mapped), which the run that maps it does not
/// have: such a word differs in `again`, a second dumping run's.
pub(crate) fn finish(
    raw: &[u8],
    again: &[u8],
    keep_statics: &[(u64, u64)],
    keep_tls: &[(u64, u64)],
    initial: &dyn Fn(u64, usize) -> Vec<u8>,
    tls_initial: &dyn Fn(u64, usize) -> Vec<u8>,
) -> Result<Dump, String> {
    let mut dump = Dump::decode(raw)?;
    // A word that points into the dumping process's own memory differs in a second dumping
    // run, whose addresses the kernel places elsewhere; an integer that happens to fall in such
    // a range does not.
    let second = Dump::decode(again)?;
    if !same_layout(&dump, &second) {
        return Err("two dumping runs left different memory layouts".into());
    }
    let mut stray = stray_words(&dump, &second, keep_statics, keep_tls);
    let statics = std::mem::take(&mut dump.statics);
    dump.statics = statics
        .iter()
        .flat_map(|(base, bytes)| changed_words(*base, bytes, keep_statics, initial))
        .collect();
    // The thread-local block is kept as distances below the thread pointer: as addresses of a
    // block whose base is 0, its patches' places are negated back.
    dump.tls = tls_patches(&std::mem::take(&mut dump.tls), keep_tls, tls_initial);
    stray.retain(|(_, count)| *count != 0);
    if !stray.is_empty() {
        return Err(format!(
            "dumped words point into the dumping process's own memory: {stray:?}"
        ));
    }
    dump.foreign.clear();
    Ok(dump)
}

/// Whether two dumps of one process lay out the same memory: the same runs, statics and
/// thread-local words, each of the same length.
fn same_layout(dump: &Dump, second: &Dump) -> bool {
    dump.runs.len() == second.runs.len()
        && dump
            .runs
            .iter()
            .zip(&second.runs)
            .all(|(a, b)| a.0 == b.0 && a.1.len() == b.1.len())
        && dump
            .statics
            .iter()
            .zip(&second.statics)
            .all(|(a, b)| a.0 == b.0 && a.1.len() == b.1.len())
        && dump
            .tls
            .iter()
            .zip(&second.tls)
            .all(|(a, b)| a.0 == b.0 && a.1.len() == b.1.len())
}

/// The foreign ranges, each with the count of words that point into it and differ between the
/// two dumps, within the ranges the statics and thread-local block keep.
fn stray_words(
    dump: &Dump,
    second: &Dump,
    keep_statics: &[(u64, u64)],
    keep_tls: &[(u64, u64)],
) -> Vec<(String, usize)> {
    let mut stray: Vec<(String, usize)> = dump
        .foreign
        .iter()
        .map(|(_, _, name)| (name.clone(), 0))
        .collect();
    let in_keep = |address: u64, keep: &[(u64, u64)]| {
        keep.iter()
            .any(|&(start, end)| (start..end).contains(&address))
    };
    for (a, b) in dump.runs.iter().zip(&second.runs) {
        count_stray_words(&dump.foreign, &mut stray, a.0, &a.1, &b.1, &|_| true);
    }
    for (a, b) in dump.statics.iter().zip(&second.statics) {
        let kept = |address| in_keep(address, keep_statics);
        count_stray_words(&dump.foreign, &mut stray, a.0, &a.1, &b.1, &kept);
    }
    for (a, b) in dump.tls.iter().zip(&second.tls) {
        // Offsets within the block; a kept range is distances below its end.
        let size = a.0;
        let kept = |offset| {
            keep_tls
                .iter()
                .any(|&(below, above)| (size - below..size - above).contains(&offset))
        };
        count_stray_words(&dump.foreign, &mut stray, 0, &a.1, &b.1, &kept);
    }
    stray
}

/// The changed words of a dump's thread-local blocks that its kept ranges name, as distances below
/// each block's end, with the patch bytes.
fn tls_patches(
    tls: &[(u64, Vec<u8>)],
    keep_tls: &[(u64, u64)],
    tls_initial: &dyn Fn(u64, usize) -> Vec<u8>,
) -> Vec<(u64, Vec<u8>)> {
    tls.iter()
        .flat_map(|(size, bytes)| {
            let keep: Vec<_> = keep_tls
                .iter()
                .map(|&(below, above)| (size - below, size - above))
                .collect();
            changed_words(0, bytes, &keep, &|start, length| {
                tls_initial(size - start, length)
            })
            .into_iter()
            .map(|(at, patch)| (size - at, patch))
            .collect::<Vec<_>>()
        })
        .collect()
}

/// Counts, into `stray`, each word of `a` (at `base`) that differs from `b`, lies where `kept`
/// says, and points into one of the `foreign` ranges.
fn count_stray_words(
    foreign: &[(u64, u64, String)],
    stray: &mut [(String, usize)],
    base: u64,
    a: &[u8],
    b: &[u8],
    kept: &dyn Fn(u64) -> bool,
) {
    for (index, (x, y)) in a
        .as_chunks::<DUMP_WORD_BYTES>()
        .0
        .iter()
        .zip(b.as_chunks::<DUMP_WORD_BYTES>().0)
        .enumerate()
    {
        if x == y || !kept(base + DUMP_WORD_BYTES as u64 * index as u64) {
            continue;
        }
        let word = u64::from_le_bytes(*x);
        if let Some(found) = foreign
            .iter()
            .position(|&(start, end, _)| (start..end).contains(&word))
        {
            stray[found].1 += 1;
        }
    }
}

/// The patches of the words of `bytes`, at `base`, that the `keep` ranges name and that differ
/// from `before`'s bytes there: each patch's address and bytes.
fn changed_words(
    base: u64,
    bytes: &[u8],
    keep: &[(u64, u64)],
    before: &dyn Fn(u64, usize) -> Vec<u8>,
) -> Vec<(u64, Vec<u8>)> {
    let mut patches: Vec<(u64, Vec<u8>)> = Vec::new();
    let end = base + bytes.len() as u64;
    for &(start, stop) in keep {
        let (start, stop) = (start.max(base), stop.min(end));
        if start >= stop {
            continue;
        }
        let now = &bytes[(start - base) as usize..(stop - base) as usize];
        let then = before(start, now.len());
        // Whole aligned words: a changed word whose byte happens to equal its initial one (a
        // random seed's, say) would otherwise split its patch, and the image's shape, and the
        // cost of adopting it, would differ from one build to the next.
        let mut at = start;
        while at < stop {
            let next = (at + 1).next_multiple_of(DUMP_WORD_BYTES as u64).min(stop);
            let range = (at - start) as usize..(next - start) as usize;
            if now[range.clone()] != then[range.clone()] {
                match patches.last_mut() {
                    Some((place, patch)) if *place + patch.len() as u64 == at => {
                        patch.extend_from_slice(&now[range])
                    }
                    _ => patches.push((at, now[range].to_vec())),
                }
            }
            at = next;
        }
    }
    patches
}
