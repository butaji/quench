//! The `fs` module and `fs/promises`: every operation is one Rust implementation (`ops`)
//! presented through the sync, callback and promise APIs (`api`).

use crate::host::shared_vm::operation;
use crate::modules::event_target_shared_vm::{Attr, Attrs, Key};
use crate::modules::host_members::{define_data, define_value};
use crate::modules::js::{arg, get, memo, node_state, put, Context, Outcome};
use quench_runtime::{RootId, RootedError};

pub(crate) mod api;
pub(crate) mod args;
pub(crate) mod classes;
mod constants;
pub(crate) mod copy;
mod deprecation;
pub(crate) mod dir;
pub(crate) mod failure;
pub(crate) mod file_handle;
pub(crate) mod glob;
pub(crate) mod offload;
pub(crate) mod ops;
pub(crate) mod stats;
pub(crate) mod streams;

use api::Flavor;
pub(crate) use constants::fs_constants;
pub(crate) use deprecation::emit_deprecation;
use ops::Op;

/// `fs.realpathSync.native(path[, options])` declares two parameters.
const REALPATH_NATIVE_LENGTH: usize = 2;
const UV_FS_SYMLINK_DIR: i32 = 1;
const UV_FS_SYMLINK_JUNCTION: i32 = 2;
pub(super) const UV_DIRENT_UNKNOWN: i32 = 0;
pub(super) const UV_DIRENT_FILE: i32 = 1;
pub(super) const UV_DIRENT_DIR: i32 = 2;
pub(super) const UV_DIRENT_LINK: i32 = 3;
pub(super) const UV_DIRENT_FIFO: i32 = 4;
pub(super) const UV_DIRENT_SOCKET: i32 = 5;
pub(super) const UV_DIRENT_CHAR: i32 = 6;
pub(super) const UV_DIRENT_BLOCK: i32 = 7;
/// libuv's Windows-only open flags, which are no bits elsewhere.
const UV_FS_O_FILEMAP: i32 = 0;
const UV_FS_O_TEMPORARY: i32 = 0;
const UV_FS_O_SHORT_LIVED: i32 = 0;
const UV_FS_O_SEQUENTIAL: i32 = 0;
const UV_FS_O_RANDOM: i32 = 0;
const UV_FS_COPYFILE_EXCL: i32 = 1;
const UV_FS_COPYFILE_FICLONE: i32 = 2;
const UV_FS_COPYFILE_FICLONE_FORCE: i32 = 4;

/// A member of `fs` or `fs.promises`, in Node's key order.
enum Member {
    /// A public function: name, length, operation and flavor.
    Call(&'static str, usize, Op, Flavor),
    /// A member built apart.
    Other(&'static str),
}

use Flavor::{Callback as Cb, Promise as Pr, Sync as Sy};
use Member::{Call, Other};

const MODULE_MEMBERS: &[Member] = &[
    Call("appendFile", 4, Op::AppendFile, Cb),
    Call("appendFileSync", 3, Op::AppendFile, Sy),
    Call("access", 3, Op::Access, Cb),
    Call("accessSync", 2, Op::Access, Sy),
    Call("chown", 4, Op::Chown, Cb),
    Call("chownSync", 3, Op::Chown, Sy),
    Call("chmod", 3, Op::Chmod, Cb),
    Call("chmodSync", 2, Op::Chmod, Sy),
    Call("close", 1, Op::Close, Cb),
    Call("closeSync", 1, Op::Close, Sy),
    Call("copyFile", 4, Op::CopyFile, Cb),
    Call("copyFileSync", 3, Op::CopyFile, Sy),
    Call("cp", 4, Op::Cp, Cb),
    Call("cpSync", 3, Op::Cp, Sy),
    Other("createReadStream"),
    Other("createWriteStream"),
    Call("exists", 2, Op::Exists, Cb),
    Call("existsSync", 1, Op::Exists, Sy),
    Call("fchown", 4, Op::Fchown, Cb),
    Call("fchownSync", 3, Op::Fchown, Sy),
    Call("fchmod", 3, Op::Fchmod, Cb),
    Call("fchmodSync", 2, Op::Fchmod, Sy),
    Call("fdatasync", 2, Op::Fdatasync, Cb),
    Call("fdatasyncSync", 1, Op::Fdatasync, Sy),
    Call("fstat", 1, Op::Fstat, Cb),
    Call("fstatSync", 1, Op::Fstat, Sy),
    Call("fsync", 2, Op::Fsync, Cb),
    Call("fsyncSync", 1, Op::Fsync, Sy),
    Call("ftruncate", 1, Op::Ftruncate, Cb),
    Call("ftruncateSync", 1, Op::Ftruncate, Sy),
    Call("futimes", 4, Op::Futimes, Cb),
    Call("futimesSync", 3, Op::Futimes, Sy),
    Call("glob", 3, Op::Glob, Cb),
    Call("globSync", 2, Op::Glob, Sy),
    Call("lchown", 4, Op::Lchown, Cb),
    Call("lchownSync", 3, Op::Lchown, Sy),
    Other("lchmod"),
    Other("lchmodSync"),
    Call("link", 3, Op::Link, Cb),
    Call("linkSync", 2, Op::Link, Sy),
    Call("lstat", 1, Op::Lstat, Cb),
    Call("lstatSync", 1, Op::Lstat, Sy),
    Call("lutimes", 4, Op::Lutimes, Cb),
    Call("lutimesSync", 3, Op::Lutimes, Sy),
    Call("mkdir", 3, Op::Mkdir, Cb),
    Call("mkdirSync", 2, Op::Mkdir, Sy),
    Call("mkdtemp", 3, Op::Mkdtemp, Cb),
    Call("mkdtempSync", 2, Op::Mkdtemp, Sy),
    Call("mkdtempDisposableSync", 2, Op::MkdtempDisposable, Sy),
    Call("open", 4, Op::Open, Cb),
    Call("openSync", 3, Op::Open, Sy),
    Call("readdir", 3, Op::Readdir, Cb),
    Call("readdirSync", 2, Op::Readdir, Sy),
    Call("read", 6, Op::Read, Cb),
    Call("readSync", 5, Op::Read, Sy),
    Call("readv", 4, Op::Readv, Cb),
    Call("readvSync", 3, Op::Readv, Sy),
    Call("readFile", 3, Op::ReadFile, Cb),
    Call("readFileSync", 2, Op::ReadFile, Sy),
    Call("readlink", 3, Op::Readlink, Cb),
    Call("readlinkSync", 2, Op::Readlink, Sy),
    Call("realpath", 3, Op::Realpath, Cb),
    Call("realpathSync", 2, Op::Realpath, Sy),
    Call("rename", 3, Op::Rename, Cb),
    Call("renameSync", 2, Op::Rename, Sy),
    Call("rm", 3, Op::Rm, Cb),
    Call("rmSync", 2, Op::Rm, Sy),
    Call("rmdir", 3, Op::Rmdir, Cb),
    Call("rmdirSync", 2, Op::Rmdir, Sy),
    Call("stat", 1, Op::Stat, Cb),
    Call("statfs", 1, Op::Statfs, Cb),
    Call("statSync", 1, Op::Stat, Sy),
    Call("statfsSync", 1, Op::Statfs, Sy),
    Call("symlink", 4, Op::Symlink, Cb),
    Call("symlinkSync", 3, Op::Symlink, Sy),
    Call("truncate", 3, Op::Truncate, Cb),
    Call("truncateSync", 2, Op::Truncate, Sy),
    Other("unwatchFile"),
    Call("unlink", 2, Op::Unlink, Cb),
    Call("unlinkSync", 1, Op::Unlink, Sy),
    Call("utimes", 4, Op::Utimes, Cb),
    Call("utimesSync", 3, Op::Utimes, Sy),
    Other("watch"),
    Other("watchFile"),
    Call("writeFile", 4, Op::WriteFile, Cb),
    Call("writeFileSync", 3, Op::WriteFile, Sy),
    Call("write", 6, Op::Write, Cb),
    Call("writeSync", 5, Op::Write, Sy),
    Call("writev", 4, Op::Writev, Cb),
    Call("writevSync", 3, Op::Writev, Sy),
    Other("Dirent"),
    Other("Stats"),
    Other("ReadStream"),
    Other("WriteStream"),
    Other("FileReadStream"),
    Other("FileWriteStream"),
    Other("_toUnixTimestamp"),
    Other("Dir"),
    Call("opendir", 3, Op::Opendir, Cb),
    Call("opendirSync", 2, Op::Opendir, Sy),
    Other("F_OK"),
    Other("R_OK"),
    Other("W_OK"),
    Other("X_OK"),
    Other("constants"),
    Other("promises"),
];

const PROMISES_MEMBERS: &[Member] = &[
    Call("access", 1, Op::Access, Pr),
    Call("copyFile", 3, Op::CopyFile, Pr),
    Call("cp", 3, Op::Cp, Pr),
    Other("glob"),
    Call("open", 3, Op::Open, Pr),
    Call("opendir", 3, Op::Opendir, Pr),
    Call("rename", 2, Op::Rename, Pr),
    Call("truncate", 1, Op::Truncate, Pr),
    Call("rm", 2, Op::Rm, Pr),
    Call("rmdir", 2, Op::Rmdir, Pr),
    Call("mkdir", 2, Op::Mkdir, Pr),
    Call("readdir", 2, Op::Readdir, Pr),
    Call("readlink", 2, Op::Readlink, Pr),
    Call("symlink", 3, Op::Symlink, Pr),
    Call("lstat", 1, Op::Lstat, Pr),
    Call("stat", 1, Op::Stat, Pr),
    Call("statfs", 1, Op::Statfs, Pr),
    Call("link", 2, Op::Link, Pr),
    Call("unlink", 1, Op::Unlink, Pr),
    Call("chmod", 2, Op::Chmod, Pr),
    Call("lchmod", 2, Op::Lchmod, Pr),
    Call("lchown", 3, Op::Lchown, Pr),
    Call("chown", 3, Op::Chown, Pr),
    Call("utimes", 3, Op::Utimes, Pr),
    Call("lutimes", 3, Op::Lutimes, Pr),
    Call("realpath", 2, Op::Realpath, Pr),
    Call("mkdtemp", 2, Op::Mkdtemp, Pr),
    Call("mkdtempDisposable", 2, Op::MkdtempDisposable, Pr),
    Call("writeFile", 3, Op::WriteFile, Pr),
    Call("appendFile", 3, Op::AppendFile, Pr),
    Call("readFile", 2, Op::ReadFile, Pr),
    Other("watch"),
    Other("constants"),
];

/// The names `util.promisify` gives the values a callback receives after its error.
const PROMISIFY_ARGUMENTS: [(&str, [&str; 2]); 4] = [
    ("read", ["bytesRead", "buffer"]),
    ("write", ["bytesWritten", "buffer"]),
    ("readv", ["bytesRead", "buffers"]),
    ("writev", ["bytesWritten", "buffers"]),
];

/// `fsPromises.glob(pattern, options)`'s length.
const PROMISES_GLOB_LENGTH: f64 = 2.0;

/// The access constants `fs` also exposes at its top level.
const ACCESS_CONSTANTS: [(&str, i32); 4] = [
    ("F_OK", libc::F_OK),
    ("R_OK", libc::R_OK),
    ("W_OK", libc::W_OK),
    ("X_OK", libc::X_OK),
];

/// The stream classes `fs` defines on first use: the cache key of each and its builder.
const STREAM_CLASSES: [(&str, fn(&mut Context<'_>) -> Outcome); 2] = [
    ("\0fs:ReadStream", streams::read_stream_class),
    ("\0fs:WriteStream", streams::write_stream_class),
];
/// The names that reach each stream class, by its index in `STREAM_CLASSES`.
const STREAM_ACCESSORS: [(&str, usize); 4] = [
    ("ReadStream", 0),
    ("WriteStream", 1),
    ("FileReadStream", 0),
    ("FileWriteStream", 1),
];

fn functions(
    c: &mut Context<'_>,
    target: RootId,
    members: &[Member],
    other: &mut dyn FnMut(&mut Context<'_>, &str) -> Result<(), RootedError>,
) -> Result<(), RootedError> {
    for member in members {
        match *member {
            Call(name, length, op, flavor) => {
                let function = api::function(c, op, flavor, name, length)?;
                define_value(c, target, name, function, Attrs::ENUMERABLE)?;
            }
            Other(name) => other(c, name)?,
        }
    }
    Ok(())
}

/// The `fs` module. Its functions are lazy members, each built on its first observation
/// (`member_initialize`): a program that reads a file pays for `readFileSync`, not for the
/// hundred and more functions beside it. The other members are built here, in their places.
pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let module = c.object_rooted()?;
    let initializer = c.host_function(operation!("fsMemberInitialize"))?;
    for member in MODULE_MEMBERS {
        match *member {
            Call(name, ..) => {
                c.define_lazy_members_each_rooted(module, &[name], true, initializer)?
            }
            Other(name) => module_member(c, module, name)?,
        }
    }
    Ok(module)
}

/// Initializer of one lazy `fs` function: `holder` is the module, `key` the member's name.
pub(crate) fn member_initialize(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let module = arg(c, args, 0);
    let key = arg(c, args, 1);
    let name = c.to_string(key)?;
    let Some(&Call(name, length, op, flavor)) = MODULE_MEMBERS
        .iter()
        .find(|member| matches!(member, Call(member, ..) if *member == name))
    else {
        return Err(RootedError::host(format!("fs has no function {name}")));
    };
    let function = api::function(c, op, flavor, name, length)?;
    decorate_function(c, name, function)?;
    define_value(c, module, name, function, Attrs::ENUMERABLE)?;
    Ok(c.undefined())
}

/// What Node adds to some `fs` functions: `realpath.native`, the names `util.promisify` gives a
/// callback's results, and `exists`'s custom promisified form.
fn decorate_function(c: &mut Context<'_>, name: &str, function: RootId) -> Result<(), RootedError> {
    if let Some(op) = [("realpathSync", Sy), ("realpath", Cb)]
        .into_iter()
        .find_map(|(realpath, op)| (realpath == name).then_some(op))
    {
        let native = api::function(c, Op::RealpathNative, op, "native", REALPATH_NATIVE_LENGTH)?;
        put(c, function, "native", native)?;
    }
    if let Some((_, values)) = PROMISIFY_ARGUMENTS
        .iter()
        .find(|(member, _)| *member == name)
    {
        let promisify_arguments =
            crate::modules::util_module_shared_vm::primordials::promisify_args_symbol(c)?;
        let names = values.map(|value| c.string_rooted(value));
        let names = c.array_rooted(&names)?;
        define_data(
            c,
            function,
            &[(Key::Rooted(promisify_arguments), names)],
            Attrs::of(&[]),
        )?;
    }
    if name == "exists" {
        let promisified = api::function(c, Op::Exists, Pr, "exists", 1)?;
        let custom =
            crate::modules::util_module_shared_vm::primordials::promisify_custom_symbol(c)?;
        define_data(
            c,
            function,
            &[(Key::Rooted(custom), promisified)],
            Attrs::of(&[]),
        )?;
    }
    Ok(())
}

/// Defines one of `fs`'s members that `MODULE_MEMBERS` marks as built apart.
fn module_member(c: &mut Context<'_>, module: RootId, name: &str) -> Result<(), RootedError> {
    if let Some(&(_, value)) = ACCESS_CONSTANTS
        .iter()
        .find(|(constant, _)| *constant == name)
    {
        let value = c.number(f64::from(value));
        return define_enumerable(c, module, name, value);
    }
    if let Some(&(_, index)) = STREAM_ACCESSORS.iter().find(|(stream, _)| *stream == name) {
        return stream_accessor(c, module, name, index);
    }
    match name {
        "constants" => define_constants_member(c, module, name),
        "promises" => define_promises_member(c, module, name),
        _ => {
            let value = builtin_member(c, name)?;
            let key = c.string_rooted(name);
            define_data(c, module, &[(Key::Rooted(key), value)], Attrs::ENUMERABLE)
        }
    }
}

/// Defines `fs.constants`: the object of the file system's constants, enumerable.
fn define_constants_member(
    c: &mut Context<'_>,
    module: RootId,
    name: &str,
) -> Result<(), RootedError> {
    let constants = fs_constants(c)?;
    let key = c.string_rooted(name);
    define_data(
        c,
        module,
        &[(Key::Rooted(key), constants)],
        Attrs::of(&[Attr::Enumerable]),
    )
}

/// Defines `fs.promises` as an accessor whose getter is the promises object `promises` names.
fn define_promises_member(
    c: &mut Context<'_>,
    module: RootId,
    name: &str,
) -> Result<(), RootedError> {
    let getter = c.host_function_named(operation!("fsPromisesGet"), "get promises")?;
    classes::accessor(c, module, name, getter, None)
}

/// Defines the enumerable data member `name` on `module`.
fn define_enumerable(
    c: &mut Context<'_>,
    module: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = c.string_rooted(name);
    define_data(
        c,
        module,
        &[(Key::Rooted(key), value)],
        Attrs::of(&[Attr::Enumerable]),
    )
}

/// The accessor of a stream class on `fs`: its getter and setter read and write the class at
/// `index`.
fn stream_accessor(
    c: &mut Context<'_>,
    module: RootId,
    name: &str,
    index: usize,
) -> Result<(), RootedError> {
    let data = c.number(index as f64);
    let getter = c.host_function_named_with_data(operation!("fsStreamClassGet"), "get", data)?;
    let setter = c.host_function_named_with_data(operation!("fsStreamClassSet"), "set", data)?;
    classes::accessor(c, module, name, getter, Some(setter))
}

/// The value of an `fs` member that is a function, class or helper rather than a constant.
fn builtin_member(c: &mut Context<'_>, name: &str) -> Outcome {
    match name {
        "createReadStream" | "createWriteStream" => {
            let (_, index) = STREAM_ACCESSORS[usize::from(name == "createWriteStream")];
            let index = c.number(index as f64);
            c.host_function_named_with_data(operation!("fsCreateStream"), name, index)
        }
        "lchmod" | "lchmodSync" => Ok(c.undefined()),
        "watch" => super::fs_watch_shared_vm::watch_function(c),
        "watchFile" | "unwatchFile" => super::fs_stat_watch_shared_vm::function(c, name),
        "Dirent" => classes::root(c, classes::Root::Dirent),
        "Stats" => classes::root(c, classes::Root::DeprecatedStats),
        "Dir" => classes::root(c, classes::Root::Dir),
        "_toUnixTimestamp" => {
            c.host_function_named(operation!("fsToUnixTimestamp"), "toUnixTimestamp")
        }
        _ => Err(RootedError::host(format!(
            "fs member {name} has no builder"
        ))),
    }
}

fn promises_module(c: &mut Context<'_>) -> Outcome {
    let promises = c.object_rooted()?;
    let mut other = |c: &mut Context<'_>, name: &str| -> Result<(), RootedError> {
        let value = match name {
            "watch" => super::fs_watch_shared_vm::promise_watch_function(c)?,
            "glob" => {
                let glob = c.host_function_named(operation!("fsPromisesGlob"), "glob")?;
                let length = c.number(PROMISES_GLOB_LENGTH);
                define_value(c, glob, "length", length, Attrs::CONFIGURABLE)?;
                glob
            }
            _ => fs_constants(c)?,
        };
        let key = c.string_rooted(name);
        define_data(c, promises, &[(Key::Rooted(key), value)], Attrs::ENUMERABLE)
    };
    functions(c, promises, PROMISES_MEMBERS, &mut other)?;
    Ok(promises)
}

/// `get promises()`: the promise API, built on its first read (`fs/promises` reads it too), not
/// with `fs`, which most programs require for its synchronous and callback functions.
pub(crate) fn promises_get(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    crate::modules::js::memo(c, PROMISES_CACHE, promises_module)
}

/// The builtin cache key of the `fs.promises` object.
const PROMISES_CACHE: &str = "fs:promises";

/// The stream class an accessor's data names, made on first use.
fn stream_class(c: &mut Context<'_>, index: usize) -> Outcome {
    let (key, build) = STREAM_CLASSES[index];
    memo(c, key, build)
}

fn data_index(c: &mut Context<'_>) -> Result<usize, RootedError> {
    let data = c.host_function_data()?;
    Ok(c.to_number(data)? as usize)
}

/// `get ReadStream()` and its siblings.
pub(crate) fn stream_class_get(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let index = data_index(c)?;
    stream_class(c, index)
}

/// `set ReadStream(value)`: the module's stream class becomes `value`.
pub(crate) fn stream_class_set(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (key, _) = STREAM_CLASSES[data_index(c)?];
    let value = arg(c, args, 0);
    let retained = c.retain(value)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(key.to_owned(), retained);
    Ok(c.undefined())
}

/// `createReadStream(path, options)`: `new ReadStream(path, options)`.
pub(crate) fn create_stream(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let index = data_index(c)?;
    let class = stream_class(c, index)?;
    let (path, options) = (arg(c, args, 0), arg(c, args, 1));
    c.construct_rooted(class, class, &[path, options])
}

/// `fs._toUnixTimestamp(time, name)`.
pub(crate) fn to_unix_timestamp(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let name = arg(c, args, 1);
    let name = if crate::modules::js::is_undefined(c, name) {
        "time".to_owned()
    } else {
        c.to_string(name)?
    };
    let time = arg(c, args, 0);
    let time = args::timestamp(c, time, &name)?;
    Ok(c.number(time))
}
