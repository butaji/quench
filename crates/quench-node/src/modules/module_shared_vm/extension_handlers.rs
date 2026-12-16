//! The `Module._extensions` table: Node's default handlers, the builtin-cache copies that
//! tell a replaced handler from Node's own, and the dispatch of a file to its handler.

use super::*;
use crate::modules::js::set;
use crate::host::shared_vm::operation;

/// The builtin-cache key of `Module._extensions` (`extension_key!("")`) and of each default
/// handler, which is cached under the key with its extension appended.
macro_rules! extension_key {
    ($extension:literal) => {
        concat!("\0builtin:module/_extensions", $extension)
    };
}
const EXTENSIONS_KEY: &str = extension_key!("");
/// The extensions Node's loader registers, each with its own default handler and the key that
/// handler is cached under.
const DEFAULT_EXTENSIONS: [(&str, &str); 3] = [
    (".js", extension_key!(".js")),
    (".json", extension_key!(".json")),
    (".node", extension_key!(".node")),
];
/// The handler `findLongestRegisteredExtension` falls back to.
const FALLBACK_EXTENSION: &str = ".js";

fn cached(context: &mut NativeContext<'_>, key: &str) -> Option<RootId> {
    node_state(context)
        .borrow()
        .apis
        .builtin_cache
        .get(key)
        .copied()
}

fn cache(context: &mut NativeContext<'_>, key: String, value: RootId) -> Result<(), RootedError> {
    let value = context.retain(value)?;
    node_state(context)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(key, value);
    Ok(())
}

/// `Module._extensions` (also `require.extensions`): a null-prototype object of loaders by
/// extension, holding Node's defaults until script replaces or adds one.
pub(crate) fn extensions(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    if let Some(extensions) = cached(context, EXTENSIONS_KEY) {
        return Ok(extensions);
    }
    let extensions = context.null_object_rooted()?;
    for (extension, key) in DEFAULT_EXTENSIONS {
        let handler = context.host_function_named(operation!("moduleExtensionDefault"), "")?;
        set(context, extensions, extension, handler)?;
        cache(context, key.to_owned(), handler)?;
    }
    cache(context, EXTENSIONS_KEY.to_owned(), extensions)?;
    Ok(extensions)
}

/// `findLongestRegisteredExtension(filename)`: the longest registered suffix of the base
/// name starting at a dot other than its first character, else `.js`.
fn registered_extension(
    context: &mut NativeContext<'_>,
    extensions: RootId,
    filename: &Path,
) -> Result<String, RootedError> {
    let name = filename
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    for (index, _) in name.match_indices('.').filter(|&(index, _)| index > 0) {
        let handler = get(context, extensions, &name[index..])?;
        if context.truthy_rooted(handler)? {
            return Ok(name[index..].to_owned());
        }
    }
    Ok(FALLBACK_EXTENSION.to_owned())
}

/// `Module.prototype.load`'s dispatch: the handler script registered for `filename`'s
/// extension, or `None` while it is still Node's own, which the loader runs in place.
pub(crate) fn replaced_extension_handler(
    context: &mut NativeContext<'_>,
    filename: &Path,
) -> Result<Option<RootId>, RootedError> {
    let extensions = extensions(context)?;
    let extension = registered_extension(context, extensions, filename)?;
    let handler = get(context, extensions, &extension)?;
    let default = DEFAULT_EXTENSIONS
        .iter()
        .find(|(name, _)| *name == extension)
        .and_then(|(_, key)| cached(context, key));
    match default {
        Some(default) if context.strict_equal_rooted(default, handler)? => Ok(None),
        _ => Ok(Some(handler)),
    }
}

/// Node's own `Module._extensions[ext](module, filename)`, called by script.
pub(crate) fn extension_default(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let module = args.first().copied().unwrap_or(undefined);
    let filename = args.get(1).copied().unwrap_or(undefined);
    let filename = context.to_string(filename)?;
    crate::host::shared_vm::commonjs::execute_user_module(context, module, Path::new(&filename))?;
    Ok(undefined)
}
