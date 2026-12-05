//! The process's working directory: `process.cwd()`, and the working directory of each Windows
//! drive, which `process.env["=C:"]` names.
use super::*;

/// A drive designator such as `C:`, which a drive's working directory begins with.
const DRIVE_PREFIX_LEN: usize = 2;

pub(super) fn process_cwd(context: &mut NativeContext<'_>) -> Result<String, RootedError> {
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let cwd = get(context, process, "cwd")?;
    if context.is_callable_rooted(cwd)? {
        let value = context.call_rooted(cwd, process, &[])?;
        return context
            .string_text(value)?
            .ok_or_else(|| RootedError::host("process.cwd() returned a non-string"));
    }
    Ok(node_state(context)
        .borrow()
        .cwd
        .path()
        .to_string_lossy()
        .into_owned())
}

/// The working directory of `device` (a drive such as `C:`), or `cwd` where it has none.
pub(super) fn drive_cwd(context: &mut NativeContext<'_>, cwd: &str, device: &str) -> String {
    process_drive_cwd(context, device, cwd).unwrap_or_else(|_| cwd.to_owned())
}

fn process_drive_cwd(
    context: &mut NativeContext<'_>,
    device: &str,
    fallback: &str,
) -> Result<String, RootedError> {
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let env = get(context, process, "env")?;
    let key = context.string_rooted(&format!("={device}"));
    let value = context.get_property_rooted(env, key)?;
    let path = context
        .string_text(value)?
        .unwrap_or_else(|| fallback.to_owned());
    let chars: Vec<char> = path.chars().collect();
    let drive_matches = chars.len() >= DRIVE_PREFIX_LEN
        && chars[..DRIVE_PREFIX_LEN]
            .iter()
            .collect::<String>()
            .eq_ignore_ascii_case(device);
    if !drive_matches && chars.get(DRIVE_PREFIX_LEN) == Some(&'\\') {
        return Ok(format!("{device}\\"));
    }
    Ok(path)
}
