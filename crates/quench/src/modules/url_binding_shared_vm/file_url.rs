//! `pathToFileURL`: a path's file URL, with the characters that a file URL must escape.

use super::*;

/// RFC 1738's unsafe characters, which `EncodePathChars` percent-encodes.
const PATH_ESCAPES: &[(char, &str)] = &[
    ('\0', "%00"),
    ('\t', "%09"),
    ('\n', "%0A"),
    ('\r', "%0D"),
    (' ', "%20"),
    ('"', "%22"),
    ('#', "%23"),
    ('%', "%25"),
    ('?', "%3F"),
    ('[', "%5B"),
    ('\\', "%5C"),
    (']', "%5D"),
    ('^', "%5E"),
    ('|', "%7C"),
    ('~', "%7E"),
];
const FILE_URL_PREFIX: &str = "file://";

/// `EncodePathChars`: a file URL's text for `path`; Windows separators become `/`.
pub(super) fn encode_path_chars(path: &str, windows: bool) -> String {
    let mut encoded = String::with_capacity(FILE_URL_PREFIX.len() + path.len());
    encoded.push_str(FILE_URL_PREFIX);
    for character in path.chars() {
        match PATH_ESCAPES
            .iter()
            .find(|(escaped, _)| *escaped == character)
        {
            Some(('\\', _)) if windows => encoded.push('/'),
            Some((_, escape)) => encoded.push_str(escape),
            None => encoded.push(character),
        }
    }
    encoded
}

/// `pathToFileURL(path, windows, hostname)`.
pub(crate) fn path_to_file_url(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let path = required_text(c, args, 0)?;
    let windows = flag_argument(c, args, 1);
    let hostname = text(c, args, THIRD_ARGUMENT)?;
    let Ok(mut url) = Url::parse(&encode_path_chars(&path, windows)) else {
        return Err(invalid_url(c, Some(&path), None));
    };
    // The hostname setter reads up to a path, query or fragment delimiter (URL Standard, file
    // host state); nothing before one leaves the host empty, as for `\\?\C:\path`.
    let named = hostname
        .as_deref()
        .filter(|_| windows)
        .and_then(|hostname| hostname.split(['/', '\\', '?', '#']).next())
        .filter(|name| !name.is_empty());
    if named.is_some_and(|name| url::quirks::set_hostname(&mut url, name).is_err()) {
        return Err(invalid_url(c, Some(&path), hostname.as_deref()));
    }
    publish(c, &url)
}
