//! Runtime-neutral Win32 normalization, including device-name rules.

use super::common as shared;
use super::win32::unc_scan;

/// Node's `toNamespacedPath` returns a path this short or shorter unchanged.
const UNNAMESPACED_MAX_LEN: usize = 2;

pub(crate) fn normalize_str(path: &str) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let chars: Vec<char> = path.chars().collect();
    let len = chars.len();
    if len == 1 {
        return if shared::is_posix_separator(chars[0]) {
            "\\".into()
        } else {
            path.to_string()
        };
    }
    let root = normalize_root(&chars);
    if let Some(early) = root.early {
        return early;
    }
    let mut tail = if root.root_end < len {
        shared::normalize_string(&chars[root.root_end..], !root.absolute, '\\', true)
    } else {
        String::new()
    };
    if tail.is_empty() && !root.absolute {
        tail = ".".into();
    }
    if !tail.is_empty() && shared::is_path_separator(chars[len - 1]) {
        tail.push('\\');
    }
    finish_normalize(&chars, &root, tail)
}

pub(crate) fn to_namespaced_path(path: &str) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= UNNAMESPACED_MAX_LEN {
        return path.to_owned();
    }
    if chars[0] == '\\' && chars[1] == '\\' {
        let server = shared::UNC_PREFIX_LEN;
        if chars[server] != '?' && chars[server] != '.' {
            return format!("\\\\?\\UNC\\{}", chars[server..].iter().collect::<String>());
        }
    } else if shared::is_device_root(chars[0])
        && chars[1] == ':'
        && chars[shared::DRIVE_ROOT_LEN - 1] == '\\'
    {
        return format!("\\\\?\\{path}");
    }
    path.to_owned()
}

pub(crate) struct NormalizeRoot {
    pub root_end: usize,
    pub device: Option<String>,
    pub absolute: bool,
    pub early: Option<String>,
}

pub(crate) fn normalize_root(chars: &[char]) -> NormalizeRoot {
    let mut root = NormalizeRoot {
        root_end: 0,
        device: None,
        absolute: false,
        early: None,
    };
    if shared::is_path_separator(chars[0]) {
        root.absolute = true;
        if shared::is_path_separator(chars[1]) {
            unc_root(chars, &mut root);
        } else {
            root.root_end = 1;
        }
    } else {
        device_root(chars, &mut root);
    }
    root
}

pub(crate) fn unc_root(chars: &[char], root: &mut NormalizeRoot) {
    let Some((device, root_end)) = match_unc_full(chars) else {
        return;
    };
    match device {
        UncDevice::Device(name) => {
            root.device = Some(format!("\\\\{name}"));
            root.root_end = shared::DEVICE_NAMESPACE_PREFIX_LEN;
            reserved_device(chars, root);
        }
        UncDevice::UncOnly(server, share) => {
            root.early = Some(format!("\\\\{server}\\{share}\\"));
        }
        UncDevice::Unc(server, share) => {
            root.device = Some(format!("\\\\{server}\\{share}"));
            root.root_end = root_end;
        }
    }
}

pub(crate) enum UncDevice {
    Device(String),
    UncOnly(String, String),
    Unc(String, String),
}

pub(crate) fn match_unc_full(chars: &[char]) -> Option<(UncDevice, usize)> {
    let (j, first_part, last) = unc_scan(chars)?;
    if j != chars.len() && j == last {
        return None;
    }
    let share: String = chars[last..j].iter().collect();
    if first_part == "." || first_part == "?" {
        Some((
            UncDevice::Device(first_part),
            shared::DEVICE_NAMESPACE_PREFIX_LEN,
        ))
    } else if j == chars.len() {
        Some((UncDevice::UncOnly(first_part, share), j))
    } else {
        Some((UncDevice::Unc(first_part, share), j))
    }
}

pub(crate) fn reserved_device(chars: &[char], root: &mut NormalizeRoot) {
    let colon_index = chars.iter().position(|&c| c == ':');
    let Some(colon_index) = colon_index else {
        return;
    };
    if colon_index < shared::DEVICE_NAMESPACE_PREFIX_LEN {
        return;
    }
    let possible: String = chars[shared::DEVICE_NAMESPACE_PREFIX_LEN..=colon_index]
        .iter()
        .collect();
    if shared::is_reserved_name(
        &possible.chars().collect::<Vec<_>>(),
        possible.chars().count() - 1,
    ) {
        root.device = Some(format!("\\\\?\\{possible}"));
        root.root_end = shared::DEVICE_NAMESPACE_PREFIX_LEN + possible.chars().count();
    }
}

pub(crate) fn device_root(chars: &[char], root: &mut NormalizeRoot) {
    let len = chars.len();
    let Some(colon_index) = chars.iter().position(|&c| c == ':') else {
        return;
    };
    if colon_index == 0 {
        return;
    }
    if shared::is_device_root(chars[0]) && colon_index == 1 {
        root.device = Some(chars[..shared::WIN32_DRIVE_PREFIX_LEN].iter().collect());
        root.root_end = shared::WIN32_DRIVE_PREFIX_LEN;
        if len >= shared::DRIVE_ROOT_LEN
            && shared::is_path_separator(chars[shared::DRIVE_ROOT_LEN - 1])
        {
            root.absolute = true;
            root.root_end = shared::DRIVE_ROOT_LEN;
        }
    } else if shared::is_reserved_name(chars, colon_index) {
        root.device = Some(chars[..=colon_index].iter().collect());
        root.root_end = colon_index + 1;
    }
}

pub(crate) fn finish_normalize(chars: &[char], root: &NormalizeRoot, tail: String) -> String {
    if !root.absolute && root.device.is_none() && chars.contains(&':') {
        if let Some(cve) = cve_check(chars, &tail) {
            return cve;
        }
    }
    let colon_index = chars.iter().position(|&c| c == ':').unwrap_or(usize::MAX);
    if colon_index != usize::MAX && shared::is_reserved_name(chars, colon_index) {
        let device = root.device.clone().unwrap_or_default();
        return format!(".\\{device}{tail}");
    }
    match &root.device {
        None => {
            if root.absolute {
                format!("\\{tail}")
            } else {
                tail
            }
        }
        Some(device) => {
            if root.absolute {
                format!("{device}\\{tail}")
            } else {
                format!("{device}{tail}")
            }
        }
    }
}

pub(crate) fn cve_check(chars: &[char], tail: &str) -> Option<String> {
    let t: Vec<char> = tail.chars().collect();
    if t.len() >= shared::WIN32_DRIVE_PREFIX_LEN && shared::is_device_root(t[0]) && t[1] == ':' {
        return Some(format!(".\\{tail}"));
    }
    let len = chars.len();
    let mut index = chars.iter().position(|&c| c == ':');
    while let Some(i) = index {
        if i == len - 1
            || chars
                .get(i + 1)
                .is_some_and(|&c| shared::is_path_separator(c))
        {
            return Some(format!(".\\{tail}"));
        }
        index = chars[i + 1..]
            .iter()
            .position(|&c| c == ':')
            .map(|p| p + i + 1);
    }
    None
}
