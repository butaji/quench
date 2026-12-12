//! Runtime-neutral Win32 relative, dirname, and join operations.

use super::common as shared;
use super::win32;

pub(crate) fn relative_strings(
    from: &str,
    to: &str,
    cwd: &str,
    mut drive_cwd: impl FnMut(&str) -> String,
) -> String {
    if from == to {
        return String::new();
    }
    let from_orig = win32::resolve_strings(&[from.to_owned()], cwd, &mut drive_cwd);
    let to_orig = win32::resolve_strings(&[to.to_owned()], cwd, &mut drive_cwd);
    if from_orig == to_orig {
        return String::new();
    }
    let from_lower = from_orig.to_lowercase();
    let to_lower = to_orig.to_lowercase();
    if from_lower == to_lower {
        return String::new();
    }
    if from_orig.chars().count() != from_lower.chars().count()
        || to_orig.chars().count() != to_lower.chars().count()
    {
        return relative_split(&from_orig, &to_orig);
    }
    relative_scan(&from_orig, &to_orig, &from_lower, &to_lower)
}

pub(crate) fn relative_split(from_orig: &str, to_orig: &str) -> String {
    let mut from_split: Vec<&str> = from_orig.split('\\').collect();
    let mut to_split: Vec<&str> = to_orig.split('\\').collect();
    if from_split.last() == Some(&"") {
        from_split.pop();
    }
    if to_split.last() == Some(&"") {
        to_split.pop();
    }
    let from_len = from_split.len();
    let to_len = to_split.len();
    let length = from_len.min(to_len);
    let mut i = 0usize;
    while i < length && from_split[i].to_lowercase() == to_split[i].to_lowercase() {
        i += 1;
    }
    if i == 0 {
        return to_orig.to_string();
    }
    if i == length {
        if to_len > length {
            return to_split[i..].join("\\");
        }
        if from_len > length {
            return "\\..".repeat(from_len - 1 - i) + "..";
        }
        return String::new();
    }
    format!(
        "{}{}",
        "..\\".repeat(from_len - i),
        to_split[i..].join("\\")
    )
}

/// Length of the common run of the two character slices and the last separator in it.
fn common_run(
    f: &[char],
    t: &[char],
    from_start: usize,
    to_start: usize,
    length: usize,
) -> (usize, isize) {
    let mut last_common_sep: isize = -1;
    let mut i = 0usize;
    while i < length {
        if f[from_start + i] != t[to_start + i] {
            break;
        }
        if f[from_start + i] == '\\' {
            last_common_sep = i as isize;
        }
        i += 1;
    }
    (i, last_common_sep)
}

pub(crate) fn relative_scan(from_orig: &str, to_orig: &str, from: &str, to: &str) -> String {
    let f: Vec<char> = from.chars().collect();
    let t: Vec<char> = to.chars().collect();
    let from_start = f.iter().take_while(|&&c| c == '\\').count();
    let from_end = trim_trailing(&f, from_start);
    let to_start = t.iter().take_while(|&&c| c == '\\').count();
    let to_end = trim_trailing(&t, to_start);
    let from_len = from_end - from_start;
    let to_len = to_end - to_start;
    let length = from_len.min(to_len);
    let (i, mut last_common_sep) = common_run(&f, &t, from_start, to_start, length);
    if i != length {
        if last_common_sep == -1 {
            return to_orig.to_string();
        }
    } else if let Some(hit) = common_prefix_hit(
        to_orig,
        &f,
        &t,
        from_start,
        to_start,
        i,
        from_len,
        to_len,
        to_end,
        length,
        &mut last_common_sep,
    ) {
        return hit;
    }
    build_relative(
        from_orig,
        to_orig,
        from_start,
        from_end,
        to_start,
        to_end,
        last_common_sep,
    )
}

pub(crate) fn common_prefix_hit(
    to_orig: &str,
    f: &[char],
    t: &[char],
    from_start: usize,
    to_start: usize,
    i: usize,
    from_len: usize,
    to_len: usize,
    to_end: usize,
    length: usize,
    last_common_sep: &mut isize,
) -> Option<String> {
    if to_len > length {
        if t[to_start + i] == '\\' {
            // `from` is the exact base path for `to`.
            let a = to_start + i + 1;
            return Some(to_orig.chars().skip(a).take(to_end - a).collect());
        }
        if i == shared::WIN32_DRIVE_PREFIX_LEN {
            // `from` is the device root.
            let a = to_start + i;
            return Some(to_orig.chars().skip(a).take(to_end - a).collect());
        }
    }
    if from_len > length {
        if f[from_start + i] == '\\' {
            *last_common_sep = i as isize;
        } else if i == shared::WIN32_DRIVE_PREFIX_LEN {
            *last_common_sep = shared::DRIVE_ROOT_LEN as isize;
        }
    }
    if *last_common_sep == -1 {
        *last_common_sep = 0;
    }
    None
}

pub(crate) fn trim_trailing(chars: &[char], start: usize) -> usize {
    let mut end = chars.len();
    while end.saturating_sub(1) > start && chars[end - 1] == '\\' {
        end -= 1;
    }
    end
}

pub(crate) fn build_relative(
    from_orig: &str,
    to_orig: &str,
    from_start: usize,
    from_end: usize,
    to_start: usize,
    to_end: usize,
    last_common_sep: isize,
) -> String {
    let f: Vec<char> = from_orig.chars().collect();
    let to_chars: Vec<char> = to_orig.chars().collect();
    let mut out = String::new();
    let mut i = from_start + last_common_sep as usize + 1;
    while i <= from_end {
        if i == from_end || f[i] == '\\' {
            out.push_str(if out.is_empty() { ".." } else { "\\.." });
        }
        i += 1;
    }
    let mut to_index = to_start + last_common_sep as usize;
    if !out.is_empty() {
        let tail: String = to_chars[to_index..to_end].iter().collect();
        return format!("{out}{tail}");
    }
    if to_chars.get(to_index) == Some(&'\\') {
        to_index += 1;
    }
    to_chars[to_index..to_end].iter().collect()
}

pub(crate) fn dirname_str(path: &str) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let chars: Vec<char> = path.chars().collect();
    let len = chars.len();
    if len == 1 {
        return if shared::is_path_separator(chars[0]) {
            path.to_string()
        } else {
            ".".into()
        };
    }
    let (root_end, offset, whole) = dirname_root(&chars);
    if whole {
        return path.to_string();
    }
    let mut end: isize = -1;
    let mut matched_slash = true;
    let mut i = len as isize - 1;
    while i >= offset as isize {
        if shared::is_path_separator(chars[i as usize]) {
            if !matched_slash {
                end = i;
                break;
            }
        } else {
            matched_slash = false;
        }
        i -= 1;
    }
    if end == -1 {
        if root_end == -1 {
            return ".".into();
        }
        end = root_end;
    }
    chars[..end as usize].iter().collect()
}

pub(crate) fn dirname_root(chars: &[char]) -> (isize, usize, bool) {
    if shared::is_path_separator(chars[0]) {
        if shared::is_path_separator(chars[1]) {
            if let Some((j, _, last)) = win32::unc_scan(chars) {
                if j == chars.len() {
                    return (1, 1, true);
                }
                if j != last {
                    return ((j + 1) as isize, j + 1, false);
                }
            }
        }
        return (1, 1, false);
    }
    if shared::is_device_root(chars[0]) && chars[1] == ':' {
        let end = if chars.len() >= shared::DRIVE_ROOT_LEN
            && shared::is_path_separator(chars[shared::DRIVE_ROOT_LEN - 1])
        {
            shared::DRIVE_ROOT_LEN
        } else {
            shared::WIN32_DRIVE_PREFIX_LEN
        };
        return (end as isize, end, false);
    }
    (-1, 0, false)
}

/// Leading separators of the first part that the joined path keeps, and whether
/// the joined path's separators are normalised at all.
fn leading_separator_run(first: &[char]) -> (usize, bool) {
    let mut slash_count = 0usize;
    let mut needs_replace = true;
    if first.first().is_some_and(|&c| shared::is_path_separator(c)) {
        slash_count += 1;
        if first.len() > 1 && shared::is_path_separator(first[1]) {
            slash_count += 1;
            if first.len() > shared::UNC_PREFIX_LEN {
                if shared::is_path_separator(first[shared::UNC_PREFIX_LEN]) {
                    slash_count += 1;
                } else {
                    needs_replace = false;
                }
            }
        }
    }
    (slash_count, needs_replace)
}

/// Collapses the run of separators that follows the first `slash_count` characters
/// into a single UNC-style prefix when at least two lead.
fn collapse_leading_separators(joined: &str, mut slash_count: usize) -> String {
    let jchars: Vec<char> = joined.chars().collect();
    while slash_count < jchars.len() && shared::is_path_separator(jchars[slash_count]) {
        slash_count += 1;
    }
    if slash_count >= shared::UNC_PREFIX_LEN {
        format!("\\{}", jchars[slash_count..].iter().collect::<String>())
    } else {
        joined.to_owned()
    }
}

pub(crate) fn join_strings(parts: &[String]) -> String {
    let parts = parts
        .iter()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>();
    if parts.is_empty() {
        return ".".into();
    }
    let first: Vec<char> = parts[0].chars().collect();
    let mut joined = parts.join("\\");
    let (slash_count, needs_replace) = leading_separator_run(&first);
    if needs_replace {
        joined = collapse_leading_separators(&joined, slash_count);
    }
    if has_reserved_part(&joined) {
        return joined.replace('/', "\\");
    }
    super::win32_normalize::normalize_str(&joined)
}

pub(crate) fn has_reserved_part(joined: &str) -> bool {
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = joined;
    loop {
        match rest.find('\\') {
            Some(i) => {
                if !rest[..i].is_empty() {
                    parts.push(&rest[..i]);
                }
                rest = rest[i + 1..].trim_start_matches('\\');
                if rest.is_empty() {
                    break;
                }
            }
            None => {
                if !rest.is_empty() {
                    parts.push(rest);
                }
                break;
            }
        }
    }
    parts.iter().any(|part| {
        let chars: Vec<char> = part.chars().collect();
        chars
            .iter()
            .position(|&c| c == ':')
            .is_some_and(|i| shared::is_reserved_name(&chars, i))
    })
}
