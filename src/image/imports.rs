//! The bootstrap's import table: every host function an image may call, in one versioned table in
//! the `.qimports` section, with an ABI hash over the imports' names and signature. An image
//! records the hash it was built against; `qx build` refuses a bootstrap whose hash differs, and
//! the runtime compares it once at startup. Code compiled into an image (`.qcode`) calls through
//! the table's slots, so it stays valid across a bootstrap rebuild that keeps the hash.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::vm::NativeFn;

/// The table's identification and format version.
const MAGIC: [u8; 8] = *b"QLIMPT01";
/// The one signature every import has today: a VM native (`vm::NativeFn`).
const SIGNATURE: &str = "native(&mut Vm, Args) -> Result<usize, Value>";

/// The imports by group: each group's functions by name, in table order.
const GROUPS: &[(&str, &[(&str, NativeFn)])] = &[
    ("stdlib", crate::qc::native::stdlib::NATIVES),
    ("stdlib.prims", crate::qc::native::stdlib::PRIMS),
    ("base", crate::lib::base::FUNCTIONS),
    ("string", crate::lib::string::FUNCTIONS),
    ("math", crate::lib::math::FUNCS),
    ("os", crate::lib::os::FUNCS),
    ("io", crate::lib::io::FUNCS),
    ("io.file", crate::lib::io::FILE_FUNCS),
    ("lua", &[("load", crate::lua::load::load_native)]),
    ("qc", crate::qc::primitives::PRIMITIVES),
    ("qc.va", crate::qc::varargs::NATIVES),
    ("qc.lib", crate::qc::library::ENTRIES),
    ("qc.mix", crate::qc::mixrt::NATIVES),
    ("qc.call", &[("stdlib", crate::qc::native::stdlib::call_native), ("luagen", crate::qc::native::luagen::call_native), ("emit", crate::qc::native::emit::call_native)]),
];

const fn count() -> usize {
    let (mut n, mut g) = (0, 0);
    while g < GROUPS.len() {
        n += GROUPS[g].1.len();
        g += 1;
    }
    n
}

pub const COUNT: usize = count();

/// FNV-1a, 64 bits: the hash of the import set.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
/// Separates the hashed strings, so that no two sets hash the same text.
const SEPARATOR: u8 = 0;

const fn fnv(mut h: u64, b: &[u8]) -> u64 {
    let mut i = 0;
    while i < b.len() {
        h = (h ^ b[i] as u64).wrapping_mul(FNV_PRIME);
        i += 1;
    }
    (h ^ SEPARATOR as u64).wrapping_mul(FNV_PRIME)
}

/// The ABI hash: the format, then every import's group, name and signature, in table order.
const fn abi() -> u64 {
    let mut h = fnv(FNV_OFFSET, &MAGIC);
    let mut g = 0;
    while g < GROUPS.len() {
        let mut i = 0;
        while i < GROUPS[g].1.len() {
            h = fnv(fnv(fnv(h, GROUPS[g].0.as_bytes()), GROUPS[g].1[i].0.as_bytes()), SIGNATURE.as_bytes());
            i += 1;
        }
        g += 1;
    }
    h
}

pub const ABI: u64 = abi();

/// Natives that are not imports (a test's program, a dev session's): they take the indices after the
/// imports', in this process only. An image's heap holds none (its startup makes only imports).
static EXTRA: Mutex<Vec<NativeFn>> = Mutex::new(Vec::new());

/// The import index of the last native `index_of` found: the natives of a group are made in table
/// order, so the next one is usually the entry after it.
static HINT: AtomicUsize = AtomicUsize::new(0);

/// The index of `f`: a native in an image's heap is named by it, not by its address.
pub fn index_of(f: NativeFn) -> usize {
    let hint = HINT.load(Ordering::Relaxed);
    let next = (hint + 1) % COUNT;
    for i in [hint, next] {
        if IMPORTS.entries[i] as usize == f as usize {
            HINT.store(i, Ordering::Relaxed);
            return i;
        }
    }
    if let Some(i) = IMPORTS.entries.iter().position(|&e| e as usize == f as usize) {
        HINT.store(i, Ordering::Relaxed);
        return i;
    }
    let mut extra = EXTRA.lock().unwrap_or_else(|e| e.into_inner());
    let k = extra.iter().position(|&e| e as usize == f as usize).unwrap_or_else(|| {
        extra.push(f);
        extra.len() - 1
    });
    COUNT + k
}

/// Whether every native made so far is an import: an image's heap must hold only those.
pub fn only_imports() -> bool {
    EXTRA.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// The native function of index `index`.
#[inline(always)]
pub fn native(index: usize) -> NativeFn {
    match IMPORTS.entries.get(index) {
        Some(&f) => f,
        None => extra(index),
    }
}

/// A native that is not an import: out of line, so that a call site holds no lock.
#[cold]
#[inline(never)]
fn extra(index: usize) -> NativeFn {
    EXTRA.lock().unwrap_or_else(|e| e.into_inner())[index - COUNT]
}

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The `native` word of the import `name` of `group` (its index plus one), a constant: the code of
/// an image compares a function's native word with it.
const fn word_of(group: &str, name: &str) -> usize {
    let (mut before, mut g) = (0, 0);
    while g < GROUPS.len() {
        let (key, entries) = GROUPS[g];
        if same(key, group) {
            let mut i = 0;
            while i < entries.len() {
                if same(entries[i].0, name) {
                    return before + i + 1;
                }
                i += 1;
            }
            panic!("no such native in the group");
        }
        before += entries.len();
        g += 1;
    }
    panic!("no such import group")
}

/// The `native` word of `math.sqrt`, the native a call computes in place.
pub const MATH_SQRT: usize = word_of("stdlib", "math.sqrt");

#[repr(C)]
pub struct Imports {
    pub magic: [u8; 8],
    pub abi: u64,
    pub count: usize,
    pub entries: [NativeFn; COUNT],
}

const fn entries() -> [NativeFn; COUNT] {
    let mut out: [NativeFn; COUNT] = [GROUPS[0].1[0].1; COUNT];
    let (mut n, mut g) = (0, 0);
    while g < GROUPS.len() {
        let mut i = 0;
        while i < GROUPS[g].1.len() {
            out[n] = GROUPS[g].1[i].1;
            (n, i) = (n + 1, i + 1);
        }
        g += 1;
    }
    out
}

/// The section qx finds the table in.
pub const SECTION: &str = ".qimports";

#[used]
#[cfg_attr(target_os = "macos", unsafe(link_section = "__DATA,__qimports"))]
#[cfg_attr(not(target_os = "macos"), unsafe(link_section = ".qimports"))]
pub static IMPORTS: Imports = Imports { magic: MAGIC, abi: ABI, count: COUNT, entries: entries() };

/// The ABI hash of the table in `section`, the `.qimports` bytes of a bootstrap.
pub fn abi_of(section: &[u8]) -> Option<u64> {
    let magic = section.get(..MAGIC.len())?;
    let abi = section.get(MAGIC.len()..MAGIC.len() + size_of::<u64>())?;
    (magic == MAGIC).then(|| u64::from_le_bytes(abi.try_into().expect("8 bytes")))
}
