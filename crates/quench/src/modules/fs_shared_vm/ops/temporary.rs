//! Temporary directories: `mkdtemp` and the disposable form whose removal the host calls back.

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::*;

pub(super) fn mkdtemp(c: &mut Context<'_>, args: &[RootId]) -> Call {
    Ok(match make_temporary(c, args)? {
        Ok((encoding, created)) => encoding.project(c, created).map(Reply::Value),
        Err(error) => Err(error),
    })
}

/// `warnOnNonPortableTemplate`: once per process, since platforms disagree on whether a
/// trailing `X` of the prefix joins the random suffix.
fn warn_platform_dependent_template(c: &mut Context<'_>) -> Result<(), RootedError> {
    let shared = crate::modules::js::node_state(c);
    if std::mem::replace(
        &mut shared.borrow_mut().modules.fs_classes.template_warned,
        true,
    ) {
        return Ok(());
    }
    let global = c.global_root()?;
    let process = get(c, global, "process")?;
    let message = c.string_rooted("mkdtemp() templates ending with X are not portable. For details see: https://nodejs.org/api/fs.html");
    call_method(c, process, "emitWarning", &[message]).map(drop)
}

/// `mkdtemp(3)` over the prefix: the created directory as the caller spelled the prefix.
fn make_temporary(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<Result<(Encoding, Vec<u8>), RootedError>, RootedError> {
    let prefix = args::path(c, args[0], "prefix")?;
    let options = args::options(c, args[1])?;
    let encoding = args::encoding(c, options, UTF8)?;
    if prefix.shown.ends_with(PLATFORM_DEPENDENT_TEMPLATE) {
        warn_platform_dependent_template(c)?;
    }
    let mut template = prefix.io.into_os_string();
    template.push(TEMPORARY_SUFFIX);
    let shown = format!("{}{TEMPORARY_SUFFIX}", prefix.shown);
    let mut bytes = template.as_bytes().to_vec();
    bytes.push(0);
    // SAFETY: `bytes` is a NUL-terminated template the call rewrites in place.
    let created = unsafe { libc::mkdtemp(bytes.as_mut_ptr().cast()) };
    if created.is_null() {
        let error = io::Error::last_os_error();
        return Ok(Err(failure::system(
            c,
            &error,
            Syscall::at("mkdtemp", &shown),
        )));
    }
    bytes.pop();
    // The directory keeps the prefix as given: only the suffix is new.
    let suffix = bytes.split_off(bytes.len() - TEMPORARY_SUFFIX.len());
    let mut shown = prefix.shown.into_bytes();
    shown.extend(suffix);
    Ok(Ok((encoding, shown)))
}

/// `mkdtempDisposableSync` and `fsPromises.mkdtempDisposable`: `{ path, remove }` and the
/// matching dispose method. Removal is `rm` recursive and forced, in the creating API's
/// flavor, over the absolute path so a later `process.chdir` does not move its target.
pub(super) fn mkdtemp_disposable(c: &mut Context<'_>, args: &[RootId], flavor: Flavor) -> Call {
    let (encoding, created) = match make_temporary(c, args)? {
        Ok(created) => created,
        Err(error) => return Ok(Err(error)),
    };
    let absolute = match absolute_path(c, &created)? {
        Ok(absolute) => absolute,
        Err(error) => return Ok(Err(error)),
    };
    let settles = c.boolean(flavor == Flavor::Promise);
    let path = encoding.project(c, created)?;
    let result = c.object_rooted()?;
    put(c, result, "path", path)?;
    install_disposers(c, result, absolute, settles, flavor)?;
    Ok(Ok(Reply::Value(result)))
}

/// `path.resolve(process.cwd(), path)` for the created directory, as a string. The host's
/// descriptor-relative path would follow the directory current now, which a `chdir` replaces.
fn absolute_path(
    c: &mut Context<'_>,
    created: &[u8],
) -> Result<Result<RootId, RootedError>, RootedError> {
    let cwd = crate::modules::js::node_state(c).borrow().cwd.clone();
    let directory = match cwd.query_path() {
        Ok(directory) => directory,
        Err(error) => return Ok(Err(failure::system(c, &error, Syscall::bare("uv_cwd")))),
    };
    let absolute = directory.join(std::ffi::OsStr::from_bytes(created));
    Ok(Ok(c.string_rooted(&absolute.to_string_lossy())))
}

/// The `remove` method and the dispose symbol of a disposable directory, both over its
/// absolute path and its settling flavor.
fn install_disposers(
    c: &mut Context<'_>,
    result: RootId,
    absolute: RootId,
    settles: RootId,
    flavor: Flavor,
) -> Result<(), RootedError> {
    let remove = closure(
        c,
        crate::host::shared_vm::operation!("fsTemporaryRemove"),
        "remove",
        &[absolute, settles],
    )?;
    put(c, result, "remove", remove)?;
    let (symbol, name) = if flavor == Flavor::Promise {
        ("asyncDispose", "[Symbol.asyncDispose]")
    } else {
        ("dispose", "[Symbol.dispose]")
    };
    let key = super::super::classes::well_known_symbol(c, symbol, &format!("nodejs.{symbol}"))?;
    let dispose = closure(
        c,
        crate::host::shared_vm::operation!("fsTemporaryRemove"),
        name,
        &[absolute, settles],
    )?;
    define_data(c, result, &[(Key::Rooted(key), dispose)], Attrs::ENUMERABLE)?;
    Ok(())
}

/// The captures of a disposable directory's remove method: its absolute path and its settling
/// flavor.
const DISPOSABLE_CAPTURES: usize = 2;

/// The `remove` and dispose methods of a disposable temporary directory.
pub(crate) fn remove_temporary(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [path, settles] = captures::<DISPOSABLE_CAPTURES>(c)?;
    let flavor = if c.truthy_rooted(settles)? {
        Flavor::Promise
    } else {
        Flavor::Sync
    };
    let options = c.object_rooted()?;
    crate::modules::stream_shared_vm::put_bool(c, options, "recursive", true)?;
    crate::modules::stream_shared_vm::put_bool(c, options, "force", true)?;
    super::super::api::run(c, Op::Rm, flavor, &[path, options])
}
