//! `url.fileURLToPath` (lib/url.js): a file URL's path in the POSIX or Windows convention, as
//! text or as bytes.
use super::*;
use crate::modules::node_errors_shared_vm::ensure;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// `ERR_INVALID_FILE_URL_PATH` (lib/internal/errors.js): its `input` is the URL, the one
/// `given` or the one its text parsed to.
fn invalid_file_url_path(
    c: &mut Context<'_>,
    reason: &str,
    given: RootId,
    url: &url::Url,
) -> Result<RootedError, RootedError> {
    let error = c.type_error_rooted(&format!("File URL path {reason}"))?;
    let input = if c.is_object_rooted(given)? {
        given
    } else {
        crate::modules::url_whatwg_shared_vm::url_object(c, url)?
    };
    crate::modules::node_errors_shared_vm::decorate_type_error(
        c,
        error,
        crate::modules::codes::INVALID_FILE_URL_PATH,
    )?;
    c.assign_named_property_rooted(error, "input", input)?;
    Ok(c.throw(error))
}

/// Whether `pathname` holds an encoded `/` (or, for Windows, `\`) separator.
/// The index of the `:` after the drive letter of a Windows path that starts with `\`.
const DRIVE_COLON_INDEX: usize = 2;

/// Whether `pathname` holds an escaped `/` (`%2F`), or for Windows an escaped `\` (`%5C`).
fn has_encoded_separator(pathname: &str, windows: bool) -> bool {
    pathname
        .as_bytes()
        .windows("%2F".len())
        .any(|window| match window {
            [b'%', b'2', letter] => letter.eq_ignore_ascii_case(&b'f'),
            [b'%', b'5', letter] => windows && letter.eq_ignore_ascii_case(&b'c'),
            _ => false,
        })
}

/// The URL a `fileURLToPath` argument names: a URL string, or a URL-like object's `href`.
fn file_url_argument(c: &mut Context<'_>, input: RootId) -> Result<url::Url, RootedError> {
    if let Some(text) = c.string_text(input)? {
        return parse_url_text(c, &text);
    }
    if is_url_like(c, input)? {
        let href = get(c, input, "href")?;
        let href = c.to_string(href)?;
        return parse_url_text(c, &href);
    }
    Err(
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            input,
            "path",
            "of type string or an instance of URL",
        )?,
    )
}

/// `fileURLToPath`'s path text: the URL's file path in the chosen convention.
fn file_url_path(c: &mut Context<'_>, args: &[RootId]) -> Result<String, RootedError> {
    let input = arg(c, args, 0);
    let options = arg(c, args, 1);
    let windows = windows_option(c, options)?;
    let url = file_url_argument(c, input)?;
    if url.scheme() != "file" {
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_URL_SCHEME,
            "The URL must be of scheme file",
        ));
    }
    let hostname = url::quirks::hostname(&url).to_owned();
    let pathname = url::quirks::pathname(&url).to_owned();
    if windows {
        return windows_file_path(c, input, &url, &hostname, &pathname);
    }
    posix_file_path(c, input, &url, &hostname, &pathname)
}

/// The Windows path of a file URL: a UNC path for a host, else a drive-letter absolute path.
fn windows_file_path(
    c: &mut Context<'_>,
    input: RootId,
    url: &url::Url,
    hostname: &str,
    pathname: &str,
) -> Result<String, RootedError> {
    if has_encoded_separator(pathname, true) {
        return Err(invalid_file_url_path(
            c,
            "must not include encoded \\ or / characters",
            input,
            url,
        )?);
    }
    let path = decode_uri_component(c, &pathname.replace('/', "\\"))?;
    if !hostname.is_empty() {
        return Ok(format!("\\\\{}{path}", idna::domain_to_unicode(hostname).0));
    }
    let bytes = path.as_bytes();
    let has_letter = bytes.get(1).is_some_and(u8::is_ascii_alphabetic);
    ensure(
        !(has_letter || bytes.get(DRIVE_COLON_INDEX) != Some(&b':')),
        || invalid_file_url_path(c, "must be absolute", input, url)?,
    )?;
    Ok(path[1..].to_owned())
}

/// The POSIX path of a file URL: no host, and no encoded `/`.
fn posix_file_path(
    c: &mut Context<'_>,
    input: RootId,
    url: &url::Url,
    hostname: &str,
    pathname: &str,
) -> Result<String, RootedError> {
    if !hostname.is_empty() {
        let platform = crate::modules::process_state::platform();
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_FILE_URL_HOST,
            &format!("File URL host must be \"localhost\" or empty on {platform}"),
        ));
    }
    if has_encoded_separator(pathname, false) {
        return Err(invalid_file_url_path(
            c,
            "must not include encoded / characters",
            input,
            url,
        )?);
    }
    decode_uri_component(c, pathname)
}

/// `url.fileURLToPath(url, options)`.
pub(crate) fn file_url_to_path(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let path = file_url_path(c, args)?;
    Ok(c.string_rooted(&path))
}

/// `url.fileURLToPathBuffer(url, options)`: the path's bytes.
pub(crate) fn file_url_to_path_buffer(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let path = file_url_path(c, args)?;
    crate::modules::buffer_shared_vm::from_bytes(c, path.as_bytes())
}
