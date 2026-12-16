//! `path.posix.basename` over UTF-8 text, which names the program in the trace hint.

const SEPARATOR: u8 = b'/';

/// The start of the last path segment and the end of its last non-slash byte (`None` when the
/// path holds only slashes), scanning from the end as `lib/path.js` does.
fn last_segment(bytes: &[u8]) -> (usize, Option<usize>) {
    let mut start = 0;
    let mut matched_slash = true;
    let mut end = None;
    for index in (0..bytes.len()).rev() {
        if bytes[index] == SEPARATOR {
            if !matched_slash {
                start = index + 1;
                break;
            }
        } else if end.is_none() {
            matched_slash = false;
            end = Some(index + 1);
        }
    }
    (start, end)
}

/// Where the suffix match begins within the segment `start..top`, matched byte by byte from the
/// segment's end: the index of the match's first byte when all of `suffix` matches, `top` when
/// a byte differs, and `None` when the segment ends first.
fn suffix_end(bytes: &[u8], suffix: &[u8], start: usize, top: usize) -> Option<usize> {
    let mut remaining = suffix.len();
    for index in (start..top).rev() {
        if bytes[index] != suffix[remaining - 1] {
            return Some(top);
        }
        remaining -= 1;
        if remaining == 0 {
            return Some(index);
        }
    }
    None
}

/// `path.posix.basename(path, suffix)` (`lib/path.js`) over UTF-8 text. The module passes
/// an ASCII suffix (`'.exe'`), which matches byte by byte from the end exactly where it
/// matches code unit by code unit.
pub(super) fn basename<'a>(path: &'a str, suffix: &str) -> &'a str {
    let bytes = path.as_bytes();
    let suffix = suffix.as_bytes();
    let (start, top) = last_segment(bytes);
    if suffix.is_empty() || suffix.len() > bytes.len() {
        return top.map_or("", |top| &path[start..top]);
    }
    if suffix == bytes {
        return "";
    }
    let end = top
        .and_then(|top| {
            suffix_end(bytes, suffix, start, top).map(|end| if end == start { top } else { end })
        })
        .unwrap_or(bytes.len());
    &path[start..end]
}

#[cfg(test)]
mod tests {
    use super::basename;

    #[test]
    fn basename_is_node_posix_basename() {
        for (path, expected) in [
            ("/usr/bin/node", "node"),
            ("node", "node"),
            ("/opt/node.exe", "node"),
            ("node.exe/", "node"),
            ("/a/b/", "b"),
            (".exe", ""),
            ("x.exe.exe", "x.exe"),
            ("/", ""),
            ("", ""),
            ("a/.exe", ".exe"),
            ("quench", "quench"),
        ] {
            assert_eq!(basename(path, ".exe"), expected, "{path}");
        }
    }
}
