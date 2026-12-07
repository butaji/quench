//! The matcher edge rows of a residual image this process runs (`regexp`): each literal site's matcher, compiled from
//! its pattern and flags texts on the site's first call, searched over an ASCII subject's bytes. A pattern the byte
//! backend does not serve answers `UNSERVED`, and the image restarts as the engine's run.
use super::super::regexp::{FOUND, NOT_FOUND, UNSERVED};
use std::cell::RefCell;
use std::ops::Range;

use quench_layers::engine::closed_code::{STRING_LENGTH_BYTES, STRING_NON_ASCII};

std::thread_local! {
    /// Each literal site's matcher, by site, compiled on its first call.
    static MATCHERS: RefCell<Vec<Option<quench_regexp::Regex>>> = const { RefCell::new(Vec::new()) };
}

/// The bytes of the string value at `string`.
///
/// # Safety
/// `string` addresses a string value: its length word, then that many bytes, alive for `'a`.
unsafe fn bytes<'a>(string: *const u8) -> &'a [u8] {
    // SAFETY: the caller's contract.
    unsafe {
        let count = string.cast::<u64>().read_unaligned() & !STRING_NON_ASCII;
        core::slice::from_raw_parts(string.add(STRING_LENGTH_BYTES as usize), count as usize)
    }
}

/// Runs `search` with the matcher of literal site `site` of `pattern` and `flags`, compiled on its first call.
///
/// # Safety
/// `pattern` and `flags` address string values.
unsafe fn with_matcher<R>(
    site: i64,
    (pattern, flags): (*const u8, *const u8),
    search: impl FnOnce(&quench_regexp::Regex) -> R,
) -> Option<R> {
    let site = usize::try_from(site).ok()?;
    MATCHERS.with_borrow_mut(|matchers| {
        if matchers.len() <= site {
            matchers.resize_with(site + 1, || None);
        }
        if matchers[site].is_none() {
            // SAFETY: the caller's contract.
            let (pattern, flags) = unsafe { (bytes(pattern), bytes(flags)) };
            let (pattern, flags) = (std::str::from_utf8(pattern).ok()?, std::str::from_utf8(flags).ok()?);
            let flags = quench_regexp::Flags::from(flags);
            matchers[site] = Some(quench_regexp::Regex::with_flags(pattern, flags).ok()?);
        }
        matchers[site].as_ref().map(search)
    })
}

/// Whether literal site `site`'s matcher finds a match in the ASCII string value `subject`, searching from its start:
/// `FOUND`, `NOT_FOUND`, or `UNSERVED`.
///
/// # Safety
/// `pattern`, `flags` and `subject` address string values; `subject` is ASCII.
pub(super) unsafe extern "C" fn quench_regexp_find(
    site: i64,
    pattern: *const u8,
    flags: *const u8,
    subject: *const u8,
) -> i32 {
    // SAFETY: the caller's contract.
    let subject = unsafe { bytes(subject) };
    // SAFETY: the caller's contract.
    let found = unsafe {
        with_matcher(site, (pattern, flags), |matcher| {
            matcher.find_range_ascii(subject, 0, false)
        })
    };
    let status = match found.flatten() {
        Some(Some(_)) => FOUND,
        Some(None) => NOT_FOUND,
        None => UNSERVED,
    };
    status as i32
}

/// Writes into the support's text the ASCII string value `subject` with the matches of literal site `site`'s matcher
/// replaced by the string value `replacement`, which holds no `$` pattern: every match where the site is global,
/// else the first. `NOT_FOUND` where it wrote it, `UNSERVED` where the matcher does not serve the subject.
///
/// # Safety
/// `pattern`, `flags`, `subject` and `replacement` address string values; `subject` is ASCII.
pub(super) unsafe extern "C" fn quench_regexp_replace(
    site: i64,
    pattern: *const u8,
    flags: *const u8,
    subject: *const u8,
    replacement: *const u8,
) -> i32 {
    // SAFETY: the caller's contract.
    let (subject, replacement) = unsafe { (bytes(subject), bytes(replacement)) };
    // SAFETY: the caller's contract.
    let global = unsafe { bytes(flags) }.contains(&b'g');
    let mut ranges = Vec::new();
    // SAFETY: the caller's contract.
    let served = unsafe {
        with_matcher(site, (pattern, flags), |matcher| match global {
            true => matcher.find_all_ranges_ascii(subject, |range| ranges.push(range)),
            false => match matcher.find_range_ascii(subject, 0, false) {
                Some(found) => {
                    ranges.extend(found);
                    true
                }
                None => false,
            },
        })
    };
    if served != Some(true) {
        return UNSERVED as i32;
    }
    write_replaced(subject, replacement, &ranges);
    NOT_FOUND as i32
}

/// Writes `subject` into the support's text with each of `ranges` (in order, apart) replaced by `replacement`.
fn write_replaced(subject: &[u8], replacement: &[u8], ranges: &[Range<usize>]) {
    super::edges::quench_text_begin();
    let mut kept = 0;
    let append = |bytes: &[u8]| {
        // SAFETY: `bytes` is a whole slice.
        unsafe { super::edges::quench_text_bytes(bytes.as_ptr(), bytes.len()) }
    };
    for range in ranges {
        append(&subject[kept..range.start]);
        append(replacement);
        kept = range.end;
    }
    append(&subject[kept..]);
}
