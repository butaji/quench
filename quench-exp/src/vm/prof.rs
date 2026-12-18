//! The counting dispatch (cargo feature `prof`): every jump to a handler counts the op and the pair
//! (previous op, this op). `report` prints the nonzero pair counts to stderr as `QL-PROF` lines, which
//! `qx prof` reads. Off, none of this is compiled.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

use crate::dev::prof::TAG;
use crate::op::{COUNT, NAMES};
use super::run::HANDLERS;

/// Marks "no previous op" in the pair counts: the first dispatch of a run.
const START: usize = COUNT;

static PAIRS: [[AtomicU64; COUNT]; COUNT + 1] = [const { [const { AtomicU64::new(0) }; COUNT] }; COUNT + 1];
static PREV: AtomicUsize = AtomicUsize::new(START);

/// Handler addresses with their ops, sorted by address.
fn table() -> &'static [(u64, usize)] {
    static T: OnceLock<Vec<(u64, usize)>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t: Vec<_> = HANDLERS.iter().enumerate().map(|(op, &h)| (h as usize as u64, op)).collect();
        t.sort_unstable();
        t
    })
}

/// Counts the dispatch to the handler `word` (a cell's first word).
pub fn count(word: u64) {
    let t = table();
    if let Ok(i) = t.binary_search_by_key(&word, |&(a, _)| a) {
        let op = t[i].1;
        PAIRS[PREV.swap(op, Relaxed)][op].fetch_add(1, Relaxed);
    }
}

/// Prints `QL-PROF pair PREV OP COUNT` per op pair (`-` before the first op).
pub fn report() {
    for (prev, row) in PAIRS.iter().enumerate() {
        for (op, n) in row.iter().enumerate().map(|(op, n)| (op, n.load(Relaxed))).filter(|&(_, n)| n > 0) {
            let prev = NAMES.get(prev).copied().unwrap_or("-");
            eprintln!("{TAG} pair {prev} {} {n}", NAMES[op]);
        }
    }
}
