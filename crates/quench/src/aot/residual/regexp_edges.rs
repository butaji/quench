//! The matcher edge rows of a residual image this process runs (`regexp`): each literal site's matcher, compiled from
//! its pattern and flags texts on the site's first call, searched over an ASCII subject's bytes. A pattern the byte
//! backend does not serve answers `UNSERVED`, and the image restarts as the engine's run. A site keeps the
//! `lastIndex` of its latest object, which each evaluation of the literal resets (`quench_regexp_reset`): a global or
//! sticky search starts there and moves it as `RegExpBuiltinExec` does.
use super::super::regexp::{Scan, FOUND, NOT_FOUND, UNSERVED};
use std::cell::RefCell;
use std::ops::Range;

use quench_layers::engine::closed_code::{STRING_LENGTH_BYTES, STRING_NON_ASCII};

/// A literal site's matcher, whether it is global (`g`) and sticky (`y`), and the `lastIndex` of its latest object.
struct Site {
    regex: quench_regexp::Regex,
    global: bool,
    sticky: bool,
    last_index: usize,
}

std::thread_local! {
    /// Each literal site's matcher, by site, compiled on its first call.
    static SITES: RefCell<Vec<Option<Site>>> = const { RefCell::new(Vec::new()) };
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

/// Runs `search` with literal site `site` of `pattern` and `flags`, its matcher compiled on its first call.
///
/// # Safety
/// `pattern` and `flags` address string values.
unsafe fn with_site<R>(
    site: i64,
    (pattern, flags): (*const u8, *const u8),
    search: impl FnOnce(&mut Site) -> R,
) -> Option<R> {
    let site = usize::try_from(site).ok()?;
    SITES.with_borrow_mut(|sites| {
        if sites.len() <= site {
            sites.resize_with(site + 1, || None);
        }
        if sites[site].is_none() {
            // SAFETY: the caller's contract.
            let (pattern, flags) = unsafe { (bytes(pattern), bytes(flags)) };
            let (pattern, flags) = (std::str::from_utf8(pattern).ok()?, std::str::from_utf8(flags).ok()?);
            let regex = quench_regexp::Regex::with_flags(pattern, quench_regexp::Flags::from(flags)).ok()?;
            let (global, sticky) = (flags.contains('g'), flags.contains('y'));
            sites[site] = Some(Site { regex, global, sticky, last_index: 0 });
        }
        sites[site].as_mut().map(search)
    })
}

impl Site {
    /// The first match in `subject` (`RegExpBuiltinExec`): from `lastIndex` where the literal is global or sticky,
    /// which the match then moves past it, or to 0 where there is none; else from the start. `None` where the
    /// backend does not serve the subject.
    fn first(&mut self, subject: &[u8]) -> Option<Option<Range<usize>>> {
        if !(self.global || self.sticky) {
            return self.regex.find_range_ascii(subject, 0, false);
        }
        let found = match self.last_index <= subject.len() {
            true => self.regex.find_range_ascii(subject, self.last_index, self.sticky)?,
            false => None,
        };
        self.last_index = found.as_ref().map_or(0, |range| range.end);
        Some(found)
    }

    /// Every match in `subject`, each passed to `found`, leaving `lastIndex` at 0 where the literal is global (a
    /// global `match` or `replace`; a `split` reads none). False where the backend does not serve the subject.
    fn all(&mut self, subject: &[u8], found: impl FnMut(Range<usize>)) -> bool {
        if self.global {
            self.last_index = 0;
        }
        self.regex.find_all_ranges_ascii(subject, found)
    }
}

/// Starts literal site `site`'s new object: its `lastIndex` is 0.
pub(super) extern "C" fn quench_regexp_reset(site: i64) {
    let Ok(site) = usize::try_from(site) else {
        return;
    };
    SITES.with_borrow_mut(|sites| {
        if let Some(Some(site)) = sites.get_mut(site) {
            site.last_index = 0;
        }
    });
}

/// Whether literal site `site`'s matcher finds a match in the ASCII string value `subject`, for `scan` its first match
/// or every one (a `Scan`): `FOUND`, `NOT_FOUND`, or `UNSERVED`.
///
/// # Safety
/// `pattern`, `flags` and `subject` address string values; `subject` is ASCII.
pub(super) unsafe extern "C" fn quench_regexp_find(
    site: i64,
    pattern: *const u8,
    flags: *const u8,
    subject: *const u8,
    scan: i32,
) -> i32 {
    // SAFETY: the caller's contract.
    let subject = unsafe { bytes(subject) };
    let mut found = false;
    // SAFETY: the caller's contract.
    let served = unsafe {
        with_site(site, (pattern, flags), |site| match scan == Scan::All as i32 {
            true => site.all(subject, |_| found = true),
            false => site.first(subject).map(|range| found = range.is_some()).is_some(),
        })
    };
    let status = match (served, found) {
        (Some(true), true) => FOUND,
        (Some(true), false) => NOT_FOUND,
        _ => UNSERVED,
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
    let mut ranges = Vec::new();
    // SAFETY: the caller's contract.
    let served = unsafe {
        with_site(site, (pattern, flags), |site| match site.global {
            true => site.all(subject, |range| ranges.push(range)),
            false => site.first(subject).map(|found| ranges.extend(found)).is_some(),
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
