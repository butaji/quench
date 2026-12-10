//! The matcher edge rows of a residual image this process runs (`regexp`): each literal site's matcher, compiled from
//! its pattern and flags texts on the site's first call, searched over an ASCII subject's bytes in place, or over a
//! subject past ASCII decoded to its UTF-16 units. A search the backend does not serve answers `UNSERVED`, and the
//! image restarts as the engine's run. A site keeps the
//! `lastIndex` of its latest object, which each evaluation of the literal resets (`quench_regexp_reset`): a global or
//! sticky search starts there and moves it as `RegExpBuiltinExec` does.
use super::super::regexp::{FOUND, NOT_FOUND, Scan, UNSERVED};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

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

/// A subject as a matcher searches it: an ASCII string's bytes, whose offsets are its units, or a string past ASCII
/// with its decoding.
enum Text<'a> {
    Ascii(&'a [u8]),
    Wide(&'a str, Rc<Wide>),
}

/// A string past ASCII decoded: its UTF-16 units, and the matcher's subject over them.
struct Wide {
    units: Rc<[u16]>,
    subject: quench_regexp::Subject,
}

/// The decodings kept, by the string's address: one a string at the same address answers until the collected heap's
/// next sweep, which may free it and put another string there (`arena::sweeps`). A string of the region arena, which a
/// release frees with no sweep, is decoded on each search.
const DECODED_SLOTS: usize = 16;

std::thread_local! {
    static DECODED: RefCell<[Option<(usize, u64, Rc<Wide>)>; DECODED_SLOTS]> =
        const { RefCell::new([const { None }; DECODED_SLOTS]) };
}

/// The decoding of the string past ASCII `text` at `address`: the one kept for it, else a new one, kept where its
/// string outlives a release.
fn decoded(address: usize, text: &str) -> Rc<Wide> {
    let (sweeps, kept) = (super::arena::sweeps(), !super::arena::holds(address));
    let slot = (address / STRING_LENGTH_BYTES as usize) % DECODED_SLOTS;
    DECODED.with_borrow_mut(|decoded| match &decoded[slot] {
        Some((at, swept, wide)) if kept && (*at, *swept) == (address, sweeps) => wide.clone(),
        _ => {
            let units: Rc<[u16]> = super::wide_text::units(text).into();
            let subject = quench_regexp::Subject::from_non_ascii(units.clone());
            let wide = Rc::new(Wide { units, subject });
            if kept {
                decoded[slot] = Some((address, sweeps, wide.clone()));
            }
            wide
        }
    })
}

impl<'a> Text<'a> {
    /// The subject of the string value at `string`.
    ///
    /// # Safety
    /// `string` addresses a string value alive for `'a`, its bytes UTF-8 (`text::text_string`).
    unsafe fn of(string: *const u8) -> Self {
        // SAFETY: the caller's contract.
        let (word, bytes) = unsafe { (string.cast::<u64>().read_unaligned(), bytes(string)) };
        if word & STRING_NON_ASCII == 0 {
            return Self::Ascii(bytes);
        }
        // SAFETY: the caller's contract: the bytes are UTF-8.
        let text = unsafe { core::str::from_utf8_unchecked(bytes) };
        Self::Wide(text, decoded(string as usize, text))
    }

    /// Its count of units.
    fn len(&self) -> usize {
        match self {
            Self::Ascii(bytes) => bytes.len(),
            Self::Wide(_, wide) => wide.units.len(),
        }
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
        // The image's first matcher turns on the native search of hot programs, as a compiling mode's VM does.
        #[cfg(feature = "jit")]
        if sites.is_empty() {
            quench_layers::engine::enable_native_regexp();
        }
        if sites.len() <= site {
            sites.resize_with(site + 1, || None);
        }
        if sites[site].is_none() {
            // SAFETY: the caller's contract.
            let (pattern, flags) = unsafe { (bytes(pattern), bytes(flags)) };
            let (pattern, flags) = (
                std::str::from_utf8(pattern).ok()?,
                std::str::from_utf8(flags).ok()?,
            );
            let regex =
                quench_regexp::Regex::with_flags(pattern, quench_regexp::Flags::from(flags))
                    .ok()?;
            let (global, sticky) = (flags.contains('g'), flags.contains('y'));
            sites[site] = Some(Site {
                regex,
                global,
                sticky,
                last_index: 0,
            });
        }
        sites[site].as_mut().map(search)
    })
}

impl Site {
    /// The first match in `subject` (`RegExpBuiltinExec`): from `lastIndex` where the literal is global or sticky,
    /// which the match then moves past it, or to 0 where there is none; else from the start. `None` where the
    /// backend does not serve the subject.
    fn first(&mut self, subject: &Text) -> Option<Option<Range<usize>>> {
        if !(self.global || self.sticky) {
            return self.search(subject, 0, false);
        }
        let found = match self.last_index <= subject.len() {
            true => self.search(subject, self.last_index, self.sticky)?,
            false => None,
        };
        self.last_index = found.as_ref().map_or(0, |range| range.end);
        Some(found)
    }

    /// The match in `subject` from unit `start` (only there where `sticky`); `None` where the backend does not serve
    /// the subject.
    fn search(&self, subject: &Text, start: usize, sticky: bool) -> Option<Option<Range<usize>>> {
        match subject {
            Text::Ascii(bytes) => self.regex.find_range_ascii(bytes, start, sticky),
            Text::Wide(_, wide) => Some(self.regex.find_range_in_subject(
                &wide.subject,
                start,
                sticky,
            )),
        }
    }

    /// Every match in `subject`, each passed to `found`, leaving `lastIndex` at 0 where the literal is global (a
    /// global `match` or `replace`; a `split` reads none). False where the backend does not serve the subject.
    fn all(&mut self, subject: &Text, mut found: impl FnMut(Range<usize>)) -> bool {
        if self.global {
            self.last_index = 0;
        }
        match subject {
            Text::Ascii(bytes) => self.regex.find_all_ranges_ascii(bytes, found),
            Text::Wide(_, wide) => {
                // Each search starts past the last match, one unit past an empty one (`AdvanceStringIndex`).
                let mut start = 0;
                while start <= wide.units.len() {
                    let Some(range) = self
                        .regex
                        .find_range_in_subject(&wide.subject, start, false)
                    else {
                        break;
                    };
                    start = range.end + usize::from(range.is_empty());
                    found(range);
                }
                true
            }
        }
    }
}

/// Starts literal site `site`'s new object: its `lastIndex` is 0.
#[unsafe(no_mangle)]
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

/// Whether literal site `site`'s matcher finds a match in the string value `subject`, for `scan` its first match or
/// every one (a `Scan`): `FOUND`, `NOT_FOUND`, or `UNSERVED`.
///
/// # Safety
/// `pattern`, `flags` and `subject` address string values.
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn quench_regexp_find(
    site: i64,
    pattern: *const u8,
    flags: *const u8,
    subject: *const u8,
    scan: i32,
) -> i32 {
    // SAFETY: the caller's contract.
    let subject = unsafe { Text::of(subject) };
    let mut found = false;
    // SAFETY: the caller's contract.
    let served = unsafe {
        with_site(site, (pattern, flags), |site| {
            match scan == Scan::All as i32 {
                true => site.all(&subject, |_| found = true),
                false => site
                    .first(&subject)
                    .map(|range| found = range.is_some())
                    .is_some(),
            }
        })
    };
    let status = match (served, found) {
        (Some(true), true) => FOUND,
        (Some(true), false) => NOT_FOUND,
        _ => UNSERVED,
    };
    status as i32
}

/// Writes into the support's text the string value `subject` with the matches of literal site `site`'s matcher
/// replaced by the string value `replacement`, which holds no `$` pattern: every match where the site is global,
/// else the first. `NOT_FOUND` where it wrote it, `UNSERVED` where the matcher does not serve the subject or a match
/// splits a surrogate pair, which no UTF-8 text holds.
///
/// # Safety
/// `pattern`, `flags`, `subject` and `replacement` address string values.
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn quench_regexp_replace(
    site: i64,
    pattern: *const u8,
    flags: *const u8,
    subject: *const u8,
    replacement: *const u8,
) -> i32 {
    // SAFETY: the caller's contract.
    let (subject, replacement) = unsafe { (Text::of(subject), bytes(replacement)) };
    let mut ranges = Vec::new();
    // SAFETY: the caller's contract.
    let served = unsafe {
        with_site(site, (pattern, flags), |site| match site.global {
            true => site.all(&subject, |range| ranges.push(range)),
            false => site
                .first(&subject)
                .map(|found| ranges.extend(found))
                .is_some(),
        })
    };
    let written = served == Some(true) && write_subject(&subject, replacement, &ranges);
    match written {
        true => NOT_FOUND as i32,
        false => UNSERVED as i32,
    }
}

/// Writes the replacement of `ranges` into `subject`: whether it wrote it.
fn write_subject(subject: &Text, replacement: &[u8], ranges: &[Range<usize>]) -> bool {
    match subject {
        Text::Ascii(bytes) => {
            write_replaced(bytes, replacement, ranges);
            true
        }
        Text::Wide(text, _) => write_replaced_wide(text, replacement, ranges),
    }
}

/// `write_replaced` of a subject past ASCII, `text`, whose `ranges` are of its UTF-16 units; whether it wrote it,
/// which it does not where a range's end splits a surrogate pair.
fn write_replaced_wide(text: &str, replacement: &[u8], ranges: &[Range<usize>]) -> bool {
    let mut cursor = super::wide_text::Cursor::new(text);
    let bytes = ranges
        .iter()
        .map(|range| Some(cursor.byte(range.start)?..cursor.byte(range.end)?));
    let Some(bytes) = bytes.collect::<Option<Vec<_>>>() else {
        return false;
    };
    write_replaced(text.as_bytes(), replacement, &bytes);
    true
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
