//! `util.getCallSite` and `util.getCallSites`: frame counts, validation and the renamed warning.

use super::*;

const GET_CALL_SITE_WARNING: &str =
    "The `util.getCallSite` API has been renamed to `util.getCallSites()`.";

/// `util.getCallSite`: warns that it was renamed, then is `getCallSites`.
pub(crate) fn get_call_site(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = inspect::primordial(c, "codesWarned")?;
    let key = c.string_rooted("getCallSite");
    let warned = c.get_property_rooted(state, key)?;
    if !c.truthy_rooted(warned)? {
        let yes = c.boolean(true);
        c.set_property_rooted(state, key, yes, state)?;
        let process = process(c)?;
        let emit = get(c, process, "emitWarning")?;
        let message = c.string_rooted(GET_CALL_SITE_WARNING);
        let kind = c.string_rooted("ExperimentalWarning");
        c.call_rooted(emit, process, &[message, kind])?;
    }
    get_call_sites(c, this, args)
}

/// Frames `getCallSites` returns by default.
const DEFAULT_CALL_SITE_FRAMES: f64 = 10.0;
/// The most frames `getCallSites` returns.
const MAX_CALL_SITE_FRAMES: f64 = 200.0;

/// `util.getCallSites(frameCount, options)`.
pub(crate) fn get_call_sites(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let mut frames = arg(c, args, 0);
    let mut options = arg(c, args, 1);
    if type_of(c, frames) == ValueType::Object && type_of(c, options) == ValueType::Undefined {
        options = frames;
        frames = c.undefined();
    }
    if type_of(c, options) != ValueType::Undefined && type_of(c, options) != ValueType::Object {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, options, "options", "Object",
        )?);
    }
    let count = if type_of(c, frames) == ValueType::Undefined {
        c.number(DEFAULT_CALL_SITE_FRAMES)
    } else {
        frames
    };
    let maximum = c.number(MAX_CALL_SITE_FRAMES);
    crate::modules::util_shared_vm::validate_integer(c, count, "frameCount", 1.0, maximum)?;
    let count = c.to_number(count)? as usize;
    crate::modules::util_shared_vm::call_sites(c, count, 0)
}
