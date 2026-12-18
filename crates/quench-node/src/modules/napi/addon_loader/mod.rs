//! Loading native addons with the executable's own C library.
//!
//! The loader maps an ELF shared object itself, binds each reference to the host scope (the
//! executable's C library, the Node-API exports, and the loader's own shims) or to the objects
//! it loaded, and runs its initializers. A static executable thus never loads a second C
//! library beside its own. Loaded objects live for the process: the loader never unmaps them.

pub mod c_library;
mod dynamic;
mod elf;
mod relocate;
mod scope;
mod search;
mod tls;
mod unwind;

use dynamic::{Dynamic, Definition};
use libc::{c_char, c_int, c_void, Elf64_Phdr};
use std::{
    collections::VecDeque,
    ffi::{CStr, CString, OsStr},
    fs,
    os::unix::ffi::OsStrExt,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
    },
};

/// A loaded shared object, identified by its file's device and inode.
pub(super) struct Object {
    path: CString,
    dir: String,
    dev: u64,
    ino: u64,
    mapping: elf::Mapping,
    phdrs: Box<[Elf64_Phdr]>,
    dynamic: Dynamic,
    tls: Option<tls::TlsImage>,
    /// Indices of the objects this one needs, set once they are loaded.
    needed: OnceLock<Vec<usize>>,
    initialized: AtomicBool,
}

/// The loaded objects, by registry index. A failed load clears its slots; objects are never
/// removed once a load succeeds.
static REGISTRY: Mutex<Vec<Option<Arc<Object>>>> = Mutex::new(Vec::new());

/// A loaded object's handle: its registry index, or the global scope.
#[derive(Clone, Copy)]
pub(crate) enum Handle {
    Global,
    Object(usize),
}

/// The `RTLD_NOLOAD` flag: return only an object that is already loaded.
const RTLD_NOLOAD: c_int = libc::RTLD_NOLOAD;

/// The initializer signature: `(argc, argv, envp)`.
type Initializer = unsafe extern "C" fn(c_int, *const *const c_char, *const *const c_char);

extern "C" {
    static environ: *const *const c_char;
}

/// Opens the shared object at `path`, loading its dependencies and running its initializers.
/// An object already loaded from the same file is returned as it is. `RTLD_NOLOAD` only finds
/// loaded objects. A failure unloads what this call loaded and returns the loader's message.
pub(crate) fn open(path: &CStr, flags: c_int) -> Result<Handle, String> {
    if flags & RTLD_NOLOAD != 0 {
        return find_loaded(path);
    }
    let start = registry().len();
    let index = match load(path) {
        Ok(index) => index,
        Err(message) => {
            unregister_from(start);
            return Err(message);
        }
    };
    run_initializers(index);
    Ok(Handle::Object(index))
}

/// The handle of the object already loaded from `path`.
fn find_loaded(path: &CStr) -> Result<Handle, String> {
    let text = path.to_string_lossy().into_owned();
    let file = fs::File::open(OsStr::from_bytes(path.to_bytes()))
        .map_err(|error| elf::open_failure(&text, &error))?;
    let meta = file.metadata().map_err(|error| elf::open_failure(&text, &error))?;
    find_identity((meta.dev(), meta.ino()))
        .map(Handle::Object)
        .ok_or_else(|| format!("{text}: cannot open shared object file: No such file or directory"))
}

/// The address of `name` as `handle` sees it: the global scope, or an object and its
/// dependencies. Null when nothing defines it.
pub(crate) fn symbol(handle: &Handle, name: &CStr) -> Option<*mut c_void> {
    let definition = match *handle {
        Handle::Global => scope::global_lookup(name, &scope_snapshot())?,
        Handle::Object(index) => tree_lookup(index, name.to_bytes())?,
    };
    Some(relocate::address_of(definition) as *mut c_void)
}

/// The definition of `name` in object `root` or, breadth first, in its dependencies.
fn tree_lookup(root: usize, name: &[u8]) -> Option<Definition> {
    let mut queue = VecDeque::from([root]);
    let mut visited = Vec::new();
    while let Some(index) = queue.pop_front() {
        if visited.contains(&index) {
            continue;
        }
        visited.push(index);
        let object = object_at(index)?;
        if let Some(found) = object.define(name) {
            return Some(found);
        }
        queue.extend(object.needed());
    }
    None
}

/// The registry; a poisoned lock still holds consistent slots, so it is taken regardless.
fn registry() -> MutexGuard<'static, Vec<Option<Arc<Object>>>> {
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Every loaded object in load order: the global scope.
fn scope_snapshot() -> Vec<Arc<Object>> {
    registry().iter().flatten().cloned().collect()
}

/// The loaded object at registry `index`.
fn object_at(index: usize) -> Option<Arc<Object>> {
    registry().get(index).and_then(|slot| slot.clone())
}

/// The loaded object whose image contains `address`.
fn object_containing(address: usize) -> Option<Arc<Object>> {
    scope_snapshot().into_iter().find(|object| object.mapping.contains(address))
}

/// Adds `object` to the registry and returns its index.
fn register(object: Arc<Object>) -> usize {
    let mut objects = registry();
    objects.push(Some(object));
    objects.len() - 1
}

/// The registry index of the object loaded from the file with `identity`, if any.
fn find_identity(identity: (u64, u64)) -> Option<usize> {
    registry().iter().position(|slot| {
        slot.as_ref()
            .is_some_and(|object| (object.dev, object.ino) == identity)
    })
}

/// Clears every registry slot from `start` on: the objects one failed load registered.
fn unregister_from(start: usize) {
    for slot in registry().iter_mut().skip(start) {
        *slot = None;
    }
}

/// The directory a path names, `.` when it names none.
fn directory(path: &str) -> String {
    match Path::new(path).parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.display().to_string(),
        _ => ".".to_string(),
    }
}

/// The segment of type `kind` in `phdrs`.
fn segment(phdrs: &[Elf64_Phdr], kind: u32) -> Option<&Elf64_Phdr> {
    phdrs.iter().find(|ph| ph.p_type == kind)
}

impl Object {
    /// The object for a mapped image: its dynamic section and TLS template.
    fn new(
        path: &CStr,
        mapping: elf::Mapping,
        phdrs: Vec<Elf64_Phdr>,
        identity: (u64, u64),
    ) -> Result<Object, String> {
        let text = path.to_string_lossy().into_owned();
        let section = segment(&phdrs, libc::PT_DYNAMIC)
            .ok_or_else(|| format!("{text}: object file has no dynamic section"))?;
        // SAFETY: the PT_DYNAMIC segment is mapped in `mapping` at its bias plus its address.
        let dynamic = unsafe {
            dynamic::parse(
                mapping.bias,
                mapping.bias + section.p_vaddr as usize,
                section.p_memsz as usize,
            )
        };
        let tls = match segment(&phdrs, libc::PT_TLS) {
            Some(template) => Some(
                tls::TlsImage::new(&mapping, template)
                    .ok_or_else(|| format!("{text}: invalid ELF header"))?,
            ),
            None => None,
        };
        Ok(Object {
            path: path.to_owned(),
            dir: directory(&text),
            dev: identity.0,
            ino: identity.1,
            mapping,
            phdrs: phdrs.into_boxed_slice(),
            dynamic,
            tls,
            needed: OnceLock::new(),
            initialized: AtomicBool::new(false),
        })
    }

    /// The indices of the objects this one needs; empty until they are loaded.
    fn needed(&self) -> &[usize] {
        self.needed.get().map_or(&[], Vec::as_slice)
    }
}

/// Loads the object at `path` with its dependencies, relocates it, and returns its registry
/// index. An object already loaded from the same file is returned as it is.
fn load(path: &CStr) -> Result<usize, String> {
    let text = path.to_string_lossy().into_owned();
    let file = fs::File::open(OsStr::from_bytes(path.to_bytes()))
        .map_err(|error| elf::open_failure(&text, &error))?;
    let meta = file.metadata().map_err(|error| elf::open_failure(&text, &error))?;
    let identity = (meta.dev(), meta.ino());
    if let Some(index) = find_identity(identity) {
        return Ok(index);
    }
    let phdrs = elf::read_program_headers(&file, &text)?;
    let mapping = elf::map_segments(&file, &phdrs, &text)?;
    let object = Arc::new(Object::new(path, mapping, phdrs, identity)?);
    let index = register(Arc::clone(&object));
    let needed = load_needed(&object)?;
    relocate::apply_all(&object, &scope_snapshot())?;
    elf::protect(&object.mapping, &object.phdrs, &text)?;
    unwind::register_frames(&object);
    let _ = object.needed.set(needed);
    Ok(index)
}

/// Loads the dependencies `object` names, skipping those the host scope satisfies.
fn load_needed(object: &Object) -> Result<Vec<usize>, String> {
    let mut indices = Vec::new();
    for name in object.needed_names() {
        if search::is_host_library(&name) {
            continue;
        }
        let path = search::locate(&name, object)?;
        indices.push(load(&path)?);
    }
    Ok(indices)
}

/// Runs the initializers of object `index` after those of its dependencies, once per object.
fn run_initializers(index: usize) {
    let Some(object) = object_at(index) else {
        return;
    };
    if object.initialized.swap(true, Ordering::AcqRel) {
        return;
    }
    for &dependency in object.needed() {
        run_initializers(dependency);
    }
    call_initializers(&object);
}

/// Calls DT_INIT, then each DT_INIT_ARRAY entry, with the process's environment.
fn call_initializers(object: &Object) {
    if object.dynamic.init != 0 {
        call_initializer(object.dynamic.init);
    }
    let array = object.dynamic.init_array;
    for index in 0..array.size / std::mem::size_of::<usize>() {
        // SAFETY: the init array lies in the object's mapped image; `index` is bounded by its size.
        let address: usize = unsafe { dynamic::read_record(array.address + 8 * index) };
        if address != 0 && address != usize::MAX {
            call_initializer(address);
        }
    }
}

/// Calls the initializer at `address` with `argc` 0, no `argv`, and the environment.
fn call_initializer(address: usize) {
    // SAFETY: initializers have the `(argc, argv, envp)` signature, per the ELF gABI.
    let initializer: Initializer = unsafe { std::mem::transmute::<usize, Initializer>(address) };
    // SAFETY: `environ` is the process's environment pointer, valid for the process lifetime.
    let envp = unsafe { environ };
    // SAFETY: the initializer is the object's own code, called with its documented arguments.
    unsafe { initializer(0, std::ptr::null(), envp) };
}
