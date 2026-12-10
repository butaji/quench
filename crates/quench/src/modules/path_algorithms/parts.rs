//! Runtime-neutral basename and extension operations.

use super::common::{is_device_root, is_path_separator, is_posix_separator};
use super::win32::{DRIVE_ROOT_LEN, UNC_PREFIX_LEN, WIN32_DRIVE_PREFIX_LEN};

pub(crate) struct TailScan {
    pub start_part: usize,
    pub start_dot: isize,
    pub end: isize,
    pub pre_dot_state: i32,
}

#[derive(Default)]
pub(crate) struct PathParts {
    pub root: String,
    pub dir: String,
    pub base: String,
    pub ext: String,
    pub name: String,
}

pub(crate) fn parse_str(path: &str, windows: bool) -> PathParts {
    if path.is_empty() {
        return PathParts::default();
    }
    let chars: Vec<char> = path.chars().collect();
    let Some(root_end) = root_end(&chars, windows) else {
        return whole_path(path);
    };
    let scan = scan_tail(
        &chars,
        root_end,
        if windows { root_end } else { 0 },
        windows,
    );
    let root: String = chars[..root_end].iter().collect();
    let mut parts = PathParts {
        root: root.clone(),
        ..PathParts::default()
    };
    if scan.end != -1 {
        fill_base_parts(&chars, &scan, root_end, &mut parts);
    }
    let dir_floor = if windows { root_end } else { 0 };
    parts.dir = if scan.start_part > dir_floor {
        chars[..scan.start_part - 1].iter().collect()
    } else {
        root
    };
    parts
}

/// The root length, or `None` when the whole path is a root (a bare separator or drive).
fn root_end(chars: &[char], windows: bool) -> Option<usize> {
    if !windows {
        return Some(usize::from(chars[0] == '/'));
    }
    let len = chars.len();
    if len == 1 && is_path_separator(chars[0]) {
        return None;
    }
    if is_path_separator(chars[0]) {
        return Some(unc_root_end(chars));
    }
    if len >= WIN32_DRIVE_PREFIX_LEN && is_device_root(chars[0]) && chars[1] == ':' {
        return drive_root_end(chars);
    }
    Some(0)
}

/// Root of `\\server\share`: the server and share must each be non-empty.
fn unc_root_end(chars: &[char]) -> usize {
    let len = chars.len();
    if len <= 1 || !is_path_separator(chars[1]) {
        return 1;
    }
    let server_end = skip_while(chars, UNC_PREFIX_LEN, |code| !is_path_separator(code));
    if server_end >= len || server_end == UNC_PREFIX_LEN {
        return 1;
    }
    let separator_end = skip_while(chars, server_end, is_path_separator);
    if separator_end >= len || separator_end == server_end {
        return 1;
    }
    let share_end = skip_while(chars, separator_end, |code| !is_path_separator(code));
    if share_end == len {
        share_end
    } else if share_end != separator_end {
        share_end + 1
    } else {
        1
    }
}

fn skip_while(chars: &[char], start: usize, skip: impl Fn(char) -> bool) -> usize {
    let mut cursor = start;
    while cursor < chars.len() && skip(chars[cursor]) {
        cursor += 1;
    }
    cursor
}

fn drive_root_end(chars: &[char]) -> Option<usize> {
    let len = chars.len();
    if len <= WIN32_DRIVE_PREFIX_LEN {
        return None;
    }
    if !is_path_separator(chars[WIN32_DRIVE_PREFIX_LEN]) {
        return Some(WIN32_DRIVE_PREFIX_LEN);
    }
    if len == DRIVE_ROOT_LEN {
        None
    } else {
        Some(DRIVE_ROOT_LEN)
    }
}

fn whole_path(path: &str) -> PathParts {
    PathParts {
        root: path.to_owned(),
        dir: path.to_owned(),
        ..PathParts::default()
    }
}

fn fill_base_parts(chars: &[char], scan: &TailScan, root_end: usize, parts: &mut PathParts) {
    let end = scan.end as usize;
    let start = if scan.start_part == 0 && root_end > 0 {
        root_end
    } else {
        scan.start_part
    };
    parts.base = chars[start..end].iter().collect();
    if dotless(scan) {
        parts.name = parts.base.clone();
    } else {
        let dot = scan.start_dot as usize;
        parts.name = chars[start..dot].iter().collect();
        parts.ext = chars[dot..end].iter().collect();
    }
}

pub(crate) fn scan_tail(chars: &[char], start: usize, initial: usize, windows: bool) -> TailScan {
    let is_sep = |c: char| {
        if windows {
            is_path_separator(c)
        } else {
            is_posix_separator(c)
        }
    };
    let mut scan = TailScan {
        start_part: initial,
        start_dot: -1,
        end: -1,
        pre_dot_state: 0,
    };
    let mut matched_slash = true;
    let mut i = chars.len() as isize - 1;
    while i >= start as isize {
        let code = chars[i as usize];
        if is_sep(code) {
            if !matched_slash {
                scan.start_part = i as usize + 1;
                break;
            }
        } else {
            scan_char(&mut scan, &mut matched_slash, i, code);
        }
        i -= 1;
    }
    scan
}

pub(crate) fn scan_char(scan: &mut TailScan, matched_slash: &mut bool, i: isize, code: char) {
    if scan.end == -1 {
        *matched_slash = false;
        scan.end = i + 1;
    }
    if code == '.' {
        if scan.start_dot == -1 {
            scan.start_dot = i;
        } else if scan.pre_dot_state != 1 {
            scan.pre_dot_state = 1;
        }
    } else if scan.start_dot != -1 {
        scan.pre_dot_state = -1;
    }
}

pub(crate) fn dotless(scan: &TailScan) -> bool {
    scan.start_dot == -1
        || scan.pre_dot_state == 0
        || (scan.pre_dot_state == 1
            && scan.start_dot == scan.end - 1
            && scan.start_dot == scan.start_part as isize + 1)
}

pub(crate) fn drive_offset(chars: &[char], windows: bool) -> usize {
    if windows
        && chars.len() >= WIN32_DRIVE_PREFIX_LEN
        && is_device_root(chars[0])
        && chars[1] == ':'
    {
        WIN32_DRIVE_PREFIX_LEN
    } else {
        0
    }
}

pub(crate) fn basename_str(path: &str, suffix: Option<&str>, windows: bool) -> String {
    let chars: Vec<char> = path.chars().collect();
    let is_sep = |c: char| {
        if windows {
            is_path_separator(c)
        } else {
            is_posix_separator(c)
        }
    };
    let mut start = drive_offset(&chars, windows);
    if let Some(suffix) = suffix.filter(|s| !s.is_empty() && s.len() <= path.len()) {
        if suffix == path {
            return String::new();
        }
        return basename_suffix(&chars, &suffix.chars().collect::<Vec<_>>(), start, is_sep);
    }
    let mut end: isize = -1;
    let mut matched_slash = true;
    for i in (start..chars.len()).rev() {
        if is_sep(chars[i]) {
            if !matched_slash {
                start = i + 1;
                break;
            }
        } else if end == -1 {
            matched_slash = false;
            end = i as isize + 1;
        }
    }
    if end == -1 {
        return String::new();
    }
    chars[start..end as usize].iter().collect()
}

pub(crate) fn basename_suffix(
    chars: &[char],
    suffix: &[char],
    mut start: usize,
    is_sep: impl Fn(char) -> bool,
) -> String {
    let mut scan = SuffixScan {
        end: -1,
        matched_slash: true,
        ext_idx: suffix.len() as isize - 1,
        first_non_slash_end: -1,
    };
    for i in (start..chars.len()).rev() {
        let code = chars[i];
        if is_sep(code) {
            if !scan.matched_slash {
                start = i + 1;
                break;
            }
        } else {
            scan.step(code, i as isize, suffix);
        }
    }
    let end = scan.end;
    let first_non_slash_end = scan.first_non_slash_end;
    let end = if start as isize == end {
        first_non_slash_end
    } else if end == -1 {
        chars.len() as isize
    } else {
        end
    };
    chars[start..end.max(0) as usize].iter().collect()
}

pub(crate) struct SuffixScan {
    end: isize,
    matched_slash: bool,
    ext_idx: isize,
    first_non_slash_end: isize,
}

impl SuffixScan {
    fn step(&mut self, code: char, i: isize, suffix: &[char]) {
        if self.first_non_slash_end == -1 {
            self.matched_slash = false;
            self.first_non_slash_end = i + 1;
        }
        if self.ext_idx < 0 {
            return;
        }
        if code == suffix[self.ext_idx as usize] {
            self.ext_idx -= 1;
            if self.ext_idx == -1 {
                self.end = i;
            }
        } else {
            self.ext_idx = -1;
            self.end = self.first_non_slash_end;
        }
    }
}

pub(crate) fn extname_str(path: &str, windows: bool) -> String {
    let chars: Vec<char> = path.chars().collect();
    let start = if windows
        && chars.len() >= WIN32_DRIVE_PREFIX_LEN
        && chars[1] == ':'
        && is_device_root(chars[0])
    {
        WIN32_DRIVE_PREFIX_LEN
    } else {
        0
    };
    let scan = scan_tail(&chars, start, start, windows);
    if scan.end == -1 || dotless(&scan) {
        return String::new();
    }
    chars[scan.start_dot as usize..scan.end as usize]
        .iter()
        .collect()
}
