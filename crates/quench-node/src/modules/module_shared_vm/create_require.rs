//! The `module.createRequire` entry: the file name it receives, and the require it makes for it.

use quench_runtime::{NativeContext, RootId, RootedError};
use std::path::{Path, PathBuf};

/// The file name `createRequire` receives: a file URL or an absolute path, as Node requires.
fn require_filename(context: &mut NativeContext<'_>, input: RootId) -> Result<String, RootedError> {
    // Node deliberately tests this URL-like shape before string coercion.
    // Getter order and exceptions here are outside the conversion catch.
    let url_like = crate::modules::url_shared_vm::is_url_like(context, input)?;
    let text = context.string_text(input)?;
    let relative = text
        .as_ref()
        .is_some_and(|text| !Path::new(text).is_absolute());
    if url_like || relative {
        return file_url_filename(context, input);
    }
    text.ok_or_else(|| invalid_filename(context, input))
}

/// Converts a file URL input to its path, mapping any failure to the Node argument error.
fn file_url_filename(
    context: &mut NativeContext<'_>,
    input: RootId,
) -> Result<String, RootedError> {
    let conversion = (|| {
        let text = context.to_string(input)?;
        let text = context.string_rooted(&text);
        let undefined = context.undefined();
        let filename =
            crate::modules::url_shared_vm::file_url_to_path(context, undefined, &[text])?;
        context.to_string(filename)
    })();
    match conversion {
        Ok(filename) => Ok(filename),
        Err(error) => {
            if let Some(exception) = error.exception {
                context.release_root(exception);
            }
            Err(invalid_filename(context, input))
        }
    }
}

/// The `ERR_INVALID_ARG_VALUE` error for a `createRequire` filename.
fn invalid_filename(context: &mut NativeContext<'_>, input: RootId) -> RootedError {
    crate::modules::util_shared_vm::argument_value_error(
        context,
        input,
        "filename",
        "must be a file URL object, file URL string, or absolute path string",
    )
    .unwrap_or_else(|error| error)
}

pub(crate) fn create_require(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = args.first().copied().unwrap_or_else(|| context.undefined());
    let filename = require_filename(context, input)?;
    // A trailing separator gives the require a directory, rather than its parent.
    let trailing_separator = filename.ends_with('/') || (cfg!(windows) && filename.ends_with('\\'));
    let filename = if trailing_separator {
        PathBuf::from(filename).join("noop.js")
    } else {
        PathBuf::from(filename)
    };
    crate::host::shared_vm::commonjs::create_require(context, &filename)
}
