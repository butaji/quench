//! Runtime-neutral Win32 roots and path resolution.

use super::common as shared;

/// Length of a drive prefix (`C:`).
pub(crate) const WIN32_DRIVE_PREFIX_LEN: usize = 2;
/// Length of a drive root (`C:\`).
pub(crate) const DRIVE_ROOT_LEN: usize = 3;
/// Length of a UNC prefix (`\\`), which the server name starts after.
pub(crate) const UNC_PREFIX_LEN: usize = 2;
/// Length of a device namespace prefix (`\\.\` or `\\?\`).
pub(crate) const DEVICE_NAMESPACE_PREFIX_LEN: usize = 4;

pub(crate) fn resolve_root(chars: &[char]) -> (usize, String, bool) {
    let len = chars.len();
    let code = chars[0];
    if len == 1 {
        if shared::is_path_separator(code) {
            return (1, String::new(), true);
        }
        return (0, String::new(), false);
    }
    if shared::is_path_separator(code) {
        if shared::is_path_separator(chars[1]) {
            if let Some((device, root_end)) = match_unc(chars) {
                return (root_end, device, true);
            }
        }
        return (1, String::new(), true);
    }
    if shared::is_device_root(code) && chars[1] == ':' {
        let absolute = len > 2 && shared::is_path_separator(chars[2]);
        return (
            if absolute { 3 } else { 2 },
            chars[..2].iter().collect(),
            absolute,
        );
    }
    (0, String::new(), false)
}

/// The first index at or after `start` whose character fails `keep`, or the end.
fn advance(chars: &[char], start: usize, keep: impl Fn(char) -> bool) -> usize {
    let mut j = start;
    while j < chars.len() && keep(chars[j]) {
        j += 1;
    }
    j
}

pub(crate) fn unc_scan(chars: &[char]) -> Option<(usize, String, usize)> {
    let len = chars.len();
    let first_end = advance(chars, UNC_PREFIX_LEN, |c| !shared::is_path_separator(c));
    if first_end >= len || first_end == UNC_PREFIX_LEN {
        return None;
    }
    let first_part: String = chars[UNC_PREFIX_LEN..first_end].iter().collect();
    let separators_end = advance(chars, first_end, shared::is_path_separator);
    if separators_end >= len || separators_end == first_end {
        return None;
    }
    let share_end = advance(chars, separators_end, |c| !shared::is_path_separator(c));
    Some((share_end, first_part, separators_end))
}

pub(crate) fn match_unc(chars: &[char]) -> Option<(String, usize)> {
    let (j, first_part, last) = unc_scan(chars)?;
    if j != chars.len() && j == last {
        return None;
    }
    if first_part != "." && first_part != "?" {
        let share: String = chars[last..j].iter().collect();
        Some((format!("\\\\{first_part}\\{share}"), j))
    } else {
        Some((format!("\\\\{first_part}"), DEVICE_NAMESPACE_PREFIX_LEN))
    }
}

/// Folds the non-empty paths right to left; true once the result is complete.
fn fold_paths(acc: &mut ResolveAcc, paths: &[String]) -> bool {
    for path in paths.iter().rev().filter(|path| !path.is_empty()) {
        let chars: Vec<char> = path.chars().collect();
        let (root_end, device, is_absolute) = resolve_root(&chars);
        match acc.fold(device, &chars[root_end..], is_absolute) {
            Fold::Continue => {}
            Fold::Skip => continue,
            Fold::Break => return true,
        }
    }
    false
}

/// The cwd itself when there is no drive and the paths are empty or a lone ".".
fn rooted_cwd_answer(acc: &ResolveAcc, paths: &[String], cwd: &str) -> Option<String> {
    let single_dot = paths.len() == 1 && (paths[0].is_empty() || paths[0] == ".");
    if acc.device.is_empty()
        && (paths.is_empty() || single_dot)
        && cwd.chars().next().is_some_and(shared::is_path_separator)
    {
        return Some(if shared::WINDOWS {
            cwd.to_owned()
        } else {
            cwd.replace('/', "\\")
        });
    }
    None
}

pub(crate) fn resolve_strings(
    paths: &[String],
    cwd: &str,
    mut drive_cwd: impl FnMut(&str) -> String,
) -> String {
    let mut acc = ResolveAcc::default();
    if !fold_paths(&mut acc, paths) {
        if let Some(answer) = rooted_cwd_answer(&acc, paths, cwd) {
            return answer;
        }
        let base = if acc.device.is_empty() {
            cwd.to_owned()
        } else {
            drive_cwd(&acc.device)
        };
        let chars: Vec<char> = base.chars().collect();
        let (root_end, device, is_absolute) = resolve_root(&chars);
        let _ = acc.fold(device, &chars[root_end..], is_absolute);
    }
    acc.finish()
}

pub(crate) enum Fold {
    Continue,
    Skip,
    Break,
}

#[derive(Default)]
pub(crate) struct ResolveAcc {
    device: String,
    tail: String,
    absolute: bool,
}

impl ResolveAcc {
    /// Fold one path into the resolution (device + tail + absolute).
    fn fold(&mut self, device: String, tail: &[char], is_absolute: bool) -> Fold {
        if !device.is_empty() {
            if !self.device.is_empty() {
                if !device.eq_ignore_ascii_case(&self.device) {
                    return Fold::Skip;
                }
            } else {
                self.device = device;
            }
        }
        if self.absolute {
            if !self.device.is_empty() {
                return Fold::Break;
            }
            return Fold::Continue;
        }
        let tail: String = tail.iter().collect();
        self.tail = format!("{tail}\\{}", self.tail);
        self.absolute = is_absolute;
        if is_absolute && !self.device.is_empty() {
            return Fold::Break;
        }
        Fold::Continue
    }

    fn finish(&self) -> String {
        let tail_chars: Vec<char> = self.tail.chars().collect();
        let tail = shared::normalize_string(&tail_chars, !self.absolute, '\\', true);
        let out = if self.absolute {
            format!("{}\\{tail}", self.device)
        } else {
            format!("{}{tail}", self.device)
        };
        if out.is_empty() { ".".into() } else { out }
    }
}
