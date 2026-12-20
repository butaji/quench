//! The counting dispatch (cargo feature `prof`): every jump to a handler counts the op, the pair
//! (previous op, this op) and the function running it. `report` prints the nonzero pair counts and
//! the ops each function ran to stderr as `QL-PROF` lines, which `qx prof` reads. Off, none of this
//! is compiled.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use crate::hash::FastMap;
use std::sync::{Mutex, OnceLock};

use crate::op::{COUNT, NAMES};
use super::PROF_TAG;
use super::run::HANDLERS;
use crate::value::Value;

/// Marks "no previous op" in the pair counts: the first dispatch of a run.
const START: usize = COUNT;

static PAIRS: [[AtomicU64; COUNT]; COUNT + 1] = [const { [const { AtomicU64::new(0) }; COUNT] }; COUNT + 1];
static PREV: AtomicUsize = AtomicUsize::new(START);
/// The name reported for a function without one.
const ANONYMOUS: &str = "fn";
/// Ops run per function, by its prototype's address: (its name, the count).
static FUNS: Mutex<Option<FastMap<usize, (String, u64)>>> = Mutex::new(None);

/// Handler addresses with their ops, sorted by address.
fn table() -> &'static [(u64, usize)] {
    static T: OnceLock<Vec<(u64, usize)>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t: Vec<_> = HANDLERS.iter().enumerate().map(|(op, &h)| (h as usize as u64, op)).collect();
        t.sort_unstable();
        t
    })
}

/// Counts the dispatch to the handler `word` (a cell's first word) in the frame at `base`.
pub(crate) fn count(word: u64, base: *mut Value) {
    // SAFETY: dispatch passes a live frame base and handler word from the active VM.
    unsafe { count_unchecked(word, base) }
}

/// Counts a dispatch at a raw frame base.
///
/// # Safety
/// `base` must point to the live base slot of a VM frame for the whole call.
pub unsafe fn count_unchecked(word: u64, base: *mut Value) {
    let t = table();
    if let Ok(i) = t.binary_search_by_key(&word, |&(a, _)| a) {
        let op = t[i].1;
        PAIRS[PREV.swap(op, Relaxed)][op].fetch_add(1, Relaxed);
    }
    // SAFETY: required by this function's contract.
    let f = unsafe { super::frame::fun_unchecked(base) };
    let mut funs = FUNS.lock().expect("the function counts");
    funs.get_or_insert_default().entry(std::ptr::from_ref(f) as usize).or_insert_with(|| (if f.name.is_empty() { ANONYMOUS.to_string() } else { f.name.clone() }, 0)).1 += 1;
}

/// Prints `QL-PROF pair PREV OP COUNT` per op pair (`-` before the first op) and `QL-PROF fn NAME
/// COUNT` per function name.
pub fn report() {
    for (prev, row) in PAIRS.iter().enumerate() {
        for (op, n) in row.iter().enumerate().map(|(op, n)| (op, n.load(Relaxed))).filter(|&(_, n)| n > 0) {
            let prev = NAMES.get(prev).copied().unwrap_or("-");
            eprintln!("{PROF_TAG} pair {prev} {} {n}", NAMES[op]);
        }
    }
    let mut by_name: FastMap<String, u64> = FastMap::default();
    FUNS.lock().expect("the function counts").iter().flatten().for_each(|(_, (name, n))| *by_name.entry(name.clone()).or_default() += n);
    by_name.iter().for_each(|(name, n)| eprintln!("{PROF_TAG} fn {name} {n}"));
}
