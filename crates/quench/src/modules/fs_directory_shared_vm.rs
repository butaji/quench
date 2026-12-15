//! Raw directory scanning for the configured Node filesystem policy.
use super::fs_shared_vm::{self as fs, UV_DIRENT_DIR, UV_DIRENT_LINK, UV_DIRENT_UNKNOWN};
use crate::modules::event_target_shared_vm::{
    Attrs, DataValue, Key, Member, install_members,
};
use crate::modules::js::{Context, FOURTH_ARGUMENT, THIRD_ARGUMENT, arg, get, node_state};
use quench_runtime::{RootId, RootedError};
use std::path::{Path, PathBuf};
pub(crate) struct Entry {
    pub(crate) name: std::ffi::OsString,
    pub(crate) kind: i32,
}

/// A directory's entries in libuv's `scandir` order: sorted by name.
pub(crate) fn scan(path: &Path) -> std::io::Result<Vec<Entry>> {
    let mut entries = scan_unsorted(path)?;
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

/// A directory's entries in the order the kernel reads them (`uv_fs_readdir`).
#[cfg(target_os = "linux")]
pub(crate) fn scan_unsorted(path: &Path) -> std::io::Result<Vec<Entry>> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let path = CString::new(path.as_os_str().as_bytes())?;
    // The guard owns the directory; each returned name is copied before readdir
    // reuses its storage. errno distinguishes EOF from an actual scan failure.
    let pointer = unsafe { libc::opendir(path.as_ptr()) };
    if pointer.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    read_directory_entries(&Directory(pointer))
}

#[cfg(target_os = "linux")]
struct Directory(*mut libc::DIR);

#[cfg(target_os = "linux")]
impl Drop for Directory {
    fn drop(&mut self) {
        unsafe {
            libc::closedir(self.0);
        }
    }
}

#[cfg(target_os = "linux")]
fn read_directory_entries(directory: &Directory) -> std::io::Result<Vec<Entry>> {
    use std::{ffi::CStr, os::unix::ffi::OsStringExt};
    let mut entries = Vec::new();
    loop {
        unsafe {
            *libc::__errno_location() = 0;
        }
        let entry = unsafe { libc::readdir(directory.0) };
        if entry.is_null() {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(0) {
                return Err(error);
            }
            break;
        }
        let entry = unsafe { &*entry };
        let name = unsafe { CStr::from_ptr(entry.d_name.as_ptr()) }.to_bytes();
        if name == b"." || name == b".." {
            continue;
        }
        entries.push(Entry {
            name: std::ffi::OsString::from_vec(name.to_vec()),
            kind: dirent_kind(entry.d_type),
        });
    }
    Ok(entries)
}

#[cfg(target_os = "linux")]
fn dirent_kind(d_type: u8) -> i32 {
    match d_type {
        libc::DT_REG => fs::UV_DIRENT_FILE,
        libc::DT_DIR => UV_DIRENT_DIR,
        libc::DT_LNK => UV_DIRENT_LINK,
        libc::DT_FIFO => fs::UV_DIRENT_FIFO,
        libc::DT_SOCK => fs::UV_DIRENT_SOCKET,
        libc::DT_CHR => fs::UV_DIRENT_CHAR,
        libc::DT_BLK => fs::UV_DIRENT_BLOCK,
        _ => UV_DIRENT_UNKNOWN,
    }
}
#[cfg(not(target_os = "linux"))]
pub(crate) fn scan_unsorted(path: &Path) -> std::io::Result<Vec<Entry>> {
    std::fs::read_dir(path)?
        .map(|entry| {
            let entry = entry?;
            Ok(Entry {
                name: entry.file_name(),
                kind: fs::dir::entry_type(entry.file_type()?),
            })
        })
        .collect()
}
fn bytes(path: &std::ffi::OsStr) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        path.to_string_lossy().as_bytes().to_vec()
    }
}
fn encode(
    c: &mut Context<'_>,
    name: &std::ffi::OsStr,
    encoding: &str,
) -> Result<RootId, RootedError> {
    let bytes = bytes(name);
    if encoding == "buffer" {
        super::buffer_shared_vm::from_bytes(c, &bytes)
    } else {
        super::buffer_binding_shared_vm::decode_bytes(c, &bytes, encoding)
    }
}
pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:fs", |c| {
        let binding = c.object_rooted()?;
        let mut members = Vec::new();
        let mut functions = Vec::new();
        for (name, operation) in [
            (
                "writeFileUtf8",
                crate::host::shared_vm::marked_operation!("fsBindingWriteFileUtf8"),
            ),
            (
                "readdir",
                crate::host::shared_vm::marked_operation!("fsBindingReaddir"),
            ),
            (
                "readdirRecursive",
                crate::host::shared_vm::marked_operation!("fsBindingReaddirRecursive"),
            ),
            (
                "internalModuleStat",
                crate::host::shared_vm::marked_operation!("fsBindingInternalModuleStat"),
            ),
        ] {
            let function = c.host_function(operation.id())?;
            let function_name = c.string_rooted(name);
            let function_name_member = Member::Data(Key::Name("name"), DataValue::Capture(0));
            install_members(
                c,
                function,
                &[function_name_member],
                Attrs::CONFIGURABLE,
                &[function_name],
            )?;
            members.push(Member::Data(Key::Name(name), DataValue::Capture(functions.len())));
            functions.push(function);
        }
        install_members(c, binding, &members, Attrs::ENUMERABLE, &functions)?;
        Ok(binding)
    })
}
/// The SDK's allocation-free module/directory classifier follows symlinks and
/// returns libuv status instead of constructing Stat or Error objects.
pub(crate) fn internal_module_stat(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("internalModuleStat requires a path"))?;
    let mut path = c
        .string_text(input)?
        .ok_or_else(|| RootedError::host("internalModuleStat requires a string"))?;
    // The native SDK consumes BufferValue's C string, including its NUL boundary.
    if let Some(end) = path.find('\0') {
        path.truncate(end);
    }
    let path = node_state(c).borrow().cwd.resolve_io_path(Path::new(&path));
    let status = match std::fs::metadata(path) {
        Ok(metadata) => i32::from(metadata.is_dir()),
        Err(error) => super::fs_error_codes::code_for(&error).1,
    };
    Ok(c.number(f64::from(status)))
}

/// An asynchronous directory read's arguments: path, encoding and the file-types flag.
const READ_ARGUMENTS: usize = THIRD_ARGUMENT + 1;

fn read(c: &mut Context<'_>, args: &[RootId], recursive: bool) -> Result<RootId, RootedError> {
    if args.len() != READ_ARGUMENTS {
        return Err(RootedError::host(
            "asynchronous directory binding is unavailable",
        ));
    }
    let input = super::fs_path::native_path(c, args[0])?;
    let root = super::fs_path::resolve(c, args[0])?;
    let encoding = c.string_text(args[1])?.unwrap_or_else(|| "utf8".into());
    let encoding = if encoding == "buffer" {
        "buffer"
    } else {
        super::buffer_codec::canonical_encoding(&encoding).unwrap_or("utf8")
    };
    let enabled = c.boolean(true);
    let with_types = c.strict_equal_rooted(args[THIRD_ARGUMENT], enabled)?;
    let walk = Walk {
        root: &root,
        input: &input,
        encoding,
        recursive,
        with_types,
        pending: vec![PathBuf::new()],
        listing: Listing::default(),
    };
    let listing = walk.run(c)?;
    let names = c.array_rooted(&listing.names)?;
    if !with_types {
        return Ok(names);
    }
    if !recursive {
        return flat_entries(c, names, listing.types);
    }
    recursive_entries(c, names, listing)
}

/// What a directory walk produces: encoded names, byte type tags, and for the
/// recursive ABI the per-directory entry counts and encoded directory names.
#[derive(Default)]
struct Listing {
    names: Vec<RootId>,
    types: Vec<u8>,
    counts: Vec<u32>,
    dirs: Vec<RootId>,
}

/// A breadth-first walk of `root`; `pending` holds the directories still to scan,
/// relative to `root`.
struct Walk<'a> {
    root: &'a Path,
    input: &'a Path,
    encoding: &'a str,
    recursive: bool,
    with_types: bool,
    pending: Vec<PathBuf>,
    listing: Listing,
}

impl Walk<'_> {
    fn run(mut self, c: &mut Context<'_>) -> Result<Listing, RootedError> {
        let mut index = 0;
        while index < self.pending.len() {
            let relative = self.pending[index].clone();
            self.visit(c, &relative)?;
            index += 1;
            if !self.recursive {
                break;
            }
        }
        Ok(self.listing)
    }

    fn visit(&mut self, c: &mut Context<'_>, relative: &Path) -> Result<(), RootedError> {
        let path = self.root.join(relative);
        let entries = scan(&path).map_err(|error| error_at(c, error, self.input, relative))?;
        if self.recursive && self.with_types {
            self.listing.counts.push(entries.len() as u32);
            self.listing
                .dirs
                .push(encode(c, relative.as_os_str(), self.encoding)?);
        }
        for entry in entries {
            self.entry(c, relative, &path, entry)?;
        }
        Ok(())
    }

    fn entry(
        &mut self,
        c: &mut Context<'_>,
        relative: &Path,
        path: &Path,
        mut entry: Entry,
    ) -> Result<(), RootedError> {
        if self.recursive && descends(&mut entry, path) {
            self.pending.push(relative.join(&entry.name));
        }
        let name = if self.recursive && !self.with_types {
            relative.join(&entry.name).into_os_string()
        } else {
            entry.name
        };
        self.listing.names.push(encode(c, &name, self.encoding)?);
        if self.with_types {
            self.listing.types.push(entry.kind as u8);
        }
        Ok(())
    }
}

/// Resolves an unknown entry kind through its symlink metadata, then reports
/// whether the entry is a directory the recursive walk descends into.
fn descends(entry: &mut Entry, path: &Path) -> bool {
    let child = path.join(&entry.name);
    if entry.kind == UV_DIRENT_UNKNOWN {
        if let Ok(metadata) = std::fs::symlink_metadata(&child) {
            entry.kind = fs::dir::entry_type(metadata.file_type());
        }
    }
    entry.kind == UV_DIRENT_DIR
        || (entry.kind == UV_DIRENT_LINK && std::fs::metadata(&child).is_ok_and(|m| m.is_dir()))
}

fn flat_entries(c: &mut Context<'_>, names: RootId, types: Vec<u8>) -> Result<RootId, RootedError> {
    let values = types
        .into_iter()
        .map(|kind| c.number(f64::from(kind)))
        .collect::<Vec<_>>();
    let types = c.array_rooted(&values)?;
    c.array_rooted(&[names, types])
}

fn recursive_entries(
    c: &mut Context<'_>,
    names: RootId,
    listing: Listing,
) -> Result<RootId, RootedError> {
    let type_count = listing.types.len();
    let (storage, offset) = shared_tag_storage(listing.types, &listing.counts);
    let (types, counts) = typed_views(c, &storage, type_count, offset, listing.counts.len())?;
    let dirs = c.array_rooted(&listing.dirs)?;
    c.array_rooted(&[names, types, counts, dirs])
}

/// Node's recursive ABI shares one backing store for the byte type tags and
/// naturally aligned uint32 directory counts. Returns the store and the byte
/// offset of the counts.
fn shared_tag_storage(mut types: Vec<u8>, counts: &[u32]) -> (Vec<u8>, usize) {
    let alignment = std::mem::size_of::<u32>();
    let offset = types.len().div_ceil(alignment) * alignment;
    types.resize(offset, 0);
    for count in counts {
        types.extend_from_slice(&count.to_ne_bytes());
    }
    (types, offset)
}

/// The `Uint8Array` over the tags and the `Uint32Array` over the counts.
fn typed_views(
    c: &mut Context<'_>,
    storage: &[u8],
    type_count: usize,
    offset: usize,
    count_len: usize,
) -> Result<(RootId, RootId), RootedError> {
    c.with_startup_intrinsics(|c| {
        let storage = c.uint8_array_rooted(storage)?;
        let buffer = get(c, storage, "buffer")?;
        let global = c.global_root()?;
        let u8_constructor = get(c, global, "Uint8Array")?;
        let u32_constructor = get(c, global, "Uint32Array")?;
        let zero = c.number(0.0);
        let length = c.number(type_count as f64);
        let types = c.construct_rooted(u8_constructor, u8_constructor, &[buffer, zero, length])?;
        let offset = c.number(offset as f64);
        let length = c.number(count_len as f64);
        let counts =
            c.construct_rooted(u32_constructor, u32_constructor, &[buffer, offset, length])?;
        Ok((types, counts))
    })
}
fn error_at(
    c: &mut Context<'_>,
    error: std::io::Error,
    root: &Path,
    relative: &Path,
) -> RootedError {
    let path = if relative.as_os_str().is_empty() {
        root.to_owned()
    } else {
        root.join(relative)
    };
    fs::failure::system(
        c,
        &error,
        fs::failure::Syscall::at("scandir", &path.to_string_lossy()),
    )
}
/// `binding.writeFileUtf8(path | fd, data, flags, mode)`: `data`'s UTF-8 bytes, the whole
/// file, with policy already applied by the caller.
pub(crate) fn write_file_utf8(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (target, data, flags, mode) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
        arg(c, args, FOURTH_ARGUMENT),
    );
    let file = fs::ops::file_argument(c, target)?;
    let bytes = c
        .string_utf8(data)?
        .ok_or_else(|| RootedError::host("internal fs.writeFileUtf8 requires string data"))?;
    let flags = c.to_number(flags)? as i32;
    let mode = c.to_number(mode)? as u32;
    fs::ops::write_whole(c, &file, &bytes, flags, mode, false)?;
    Ok(c.undefined())
}

pub(crate) fn readdir(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    read(c, args, false)
}
pub(crate) fn readdir_recursive(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    read(c, args, true)
}
