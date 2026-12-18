//! The library cache: the residual of the runtime library, which every program needs and which
//! no program changes. Specializing it is most of a run's startup, so its result is kept on disk
//! as QuenchCode text and seeded into the partial evaluator on later runs.
//!
//! The artifact is `(library counter defs memo installs facts)`:
//! * `counter`: the gensym counter after the library, so new residual names stay unique;
//! * `defs`, `memo`: the residual functions and their memo keys (skeleton term ids);
//! * `installs`: `(addr index residual)` for each boot closure the library stored;
//! * `facts`: the type facts about the residual variables, which the printer reads.
//!
//! It is built in a scratch machine booted for the purpose, by specializing the empty program (the
//! front end's `warm` term), so a run never reuses the state of a build: a cold run does exactly
//! what a warm run does. The file name is a digest of the DSL sources, the format and the crate
//! version, so an edited DSL misses the cache and rebuilds it. `QUENCH_LIBRARY_CACHE=off` disables
//! the cache and `QUENCH_LIBRARY_CACHE=<dir>` names its directory (default
//! `$XDG_CACHE_HOME/quench`).

use std::collections::HashSet;
use std::sync::OnceLock;
use std::path::{Path, PathBuf};

use super::{Warm, pe_words};
use crate::dsl;
use crate::dsl_manifest::Kind;
use crate::domain::Domain;
use crate::heap::Heap;
use crate::image;
use crate::kernel::{Fault, Machine};
use crate::read;
use crate::residual::seed::{Library, ProgramCode};
use crate::residual;
use crate::term::{NodeRef, T};
use crate::trace::Phases;

const LIBRARY: &str = "library";
const FORMAT: &str = "library-6";
/// The boot image of the artifact, next to the artifact text.
const IMAGE_EXT: &str = "img";
const LIBRARY_EXT: &str = "qc";
const ENV_CACHE: &str = "QUENCH_LIBRARY_CACHE";
const OFF: &str = "off";
const EXE_LEN_BYTES: usize = std::mem::size_of::<u64>();
const EXE_TIME_BYTES: usize = std::mem::size_of::<u128>();
pub(super) const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
/// The artifact's items, the head `library` included: counter, defs, memo, installs, facts, reads.
const ARTIFACT_LEN: usize = 7;
const DEFS_AT: usize = 2;
const MEMO_AT: usize = 3;
const INSTALLS_AT: usize = 4;
const FACTS_AT: usize = 5;
const READS_AT: usize = 6;
const FACT_LEN: usize = 3;
/// The fact kind of a library memo entry: its subject is the key, its value the name it specializes to.
const MEMO_KIND: &str = "memo";

/// What a run is specialized with: the library to seed (`nil` for none) and the installs the
/// library does not hold, which the run stores lazily.
pub struct Plan {
    pub library: T,
    /// The library as words in the image (`heap::image_of`), when the image holds them; the words
    /// path grafts these instead of converting `library`.
    pub words: Option<std::ops::Range<usize>>,
    /// The library's compiled form, restored into the program's functions (`None` without it).
    pub code: Option<Library>,
    /// The partial evaluator's compiled form, which the run restores instead of printing (`None`
    /// without the cache).
    pub pe: Option<ProgramCode>,
}

/// The machine a run starts from: restored from the boot image when it is valid, else booted from
/// the DSL sources. The image holds the artifact and its facts, so `plan` need not read them again.
pub fn boot() -> Result<Machine, (String, Fault)> {
    let image = cache_file(digest(), IMAGE_EXT).and_then(|path| image::load(&path, digest()));
    image.map_or_else(dsl::boot, Ok)
}

/// The plan for a run with `installs` (every boot closure of `m`). A machine without an artifact
/// loads or builds the artifact text and writes the boot image; the facts are asserted after the
/// image is written, as on every run, so the image holds the boot state alone. A machine booted
/// from the image holds the artifact without the definitions that have register code, and their
/// compiled form (`code`), which the program restores instead of printing them; likewise the
/// partial evaluator's compiled form (`pe`).
pub fn plan(m: &mut Machine, warm: Warm) -> Result<Plan, String> {
    let nil = m.store.nil;
    let plain = Plan { library: nil, words: None, code: None, pe: None };
    let (Some(warm), Some(path)) = (warm, cache_file(digest(), LIBRARY_EXT)) else { return Ok(plain) };
    let (artifact, forms, pe) = match m.library {
        Some(artifact) => (artifact, m.library_forms.take().and_then(|at| image::library_forms(&m.store, at)), None),
        None => {
            let Some(artifact) = text_artifact(m, warm, &path) else { return Ok(plain) };
            m.library = Some(artifact);
            let pe = pe_words::compiled(m);
            write_image(m, artifact, pe.as_ref());
            (artifact, None, pe)
        }
    };
    let (words, code, pe) = match forms {
        Some(forms) => (Some(forms.words), Some(forms.code), Some(forms.pe)),
        None => (None, None, pe),
    };
    assert_facts(m, artifact);
    Ok(Plan { library: artifact, words, code, pe })
}

/// Whether the library's boot image is cached. A run that finds it builds nothing for the library,
/// so its state is the program's alone; a run that does not build the library first.
pub fn image_cached() -> bool {
    cache_file(digest(), IMAGE_EXT).is_some_and(|path| path.exists())
}

/// Writes the boot image of `m`, whose library is the full `artifact`: the image holds the
/// compiled forms of the library and of the partial evaluator, and the artifact without the
/// definitions that have register code.
fn write_image(m: &mut Machine, artifact: T, pe: Option<&ProgramCode>) {
    let Some(file) = cache_file(digest(), IMAGE_EXT) else { return };
    let (Some(code), Some(pe)) = (library_form(m, artifact), pe) else { return };
    let filtered = filtered_artifact(m, artifact, &code);
    let words = Heap::image_of(&m.store, filtered);
    if let Some(bytes) = image::write(m, digest(), Some((filtered, &code, pe, &words))) {
        let _ = write_atomically(&file, &bytes);
    }
}

/// The library's compiled form: its definitions printed as register code in a heap of a fresh
/// transfer of `m`.
fn library_form(m: &mut Machine, artifact: T) -> Option<Library> {
    let defs = definitions_of(m, artifact)?;
    let mut heap = Heap::new();
    residual::transfer(m, &mut heap);
    residual::seed::build(&mut m.store, &mut heap, &defs)
}

fn definitions_of(m: &Machine, artifact: T) -> Option<Vec<T>> {
    let items = m.store.items(artifact)?;
    Some(m.store.items(*items.get(DEFS_AT)?)?.to_vec())
}

/// The artifact of `code`'s library without the definitions that have register code: the program
/// is printed with the rest, and the compiled form supplies the others.
fn filtered_artifact(m: &mut Machine, artifact: T, code: &Library) -> T {
    let defs = definitions_of(m, artifact).unwrap_or_default();
    let kept: Vec<T> = defs.into_iter().zip(&code.funcs).filter(|(_, f)| f.is_none()).map(|(d, _)| d).collect();
    let kept = m.store.list(&kept);
    let items = m.store.items(artifact).map(<[T]>::to_vec).unwrap_or_default();
    let parts = [items[1], kept, items[MEMO_AT], items[INSTALLS_AT], items[FACTS_AT], items[READS_AT]];
    m.store.app(LIBRARY, &parts)
}

/// The artifact text at `path`, read into `m`; built first when it is missing.
fn text_artifact(m: &mut Machine, warm: &dyn Fn(&mut Machine) -> Result<T, String>, path: &Path) -> Option<T> {
    match load(m, path) {
        Some(artifact) => Some(artifact),
        None if build(warm, path).is_some() => load(m, path),
        None => None,
    }
}

/// The digest the cache files are named by: the format, the crate version, the running
/// executable's identity and the DSL sources as boot reads them, so a build never reads the image
/// or the compiled form of another build. Computed once per process; the built-in sources are a
/// build constant, and `QUENCH_DEV=qc-live` reads the live sources once per run.
#[must_use]
pub fn digest() -> u64 {
    static KEY: OnceLock<u64> = OnceLock::new();
    *KEY.get_or_init(|| {
        let mut h = fnv(FNV_OFFSET, FORMAT.as_bytes());
        h = fnv(h, env!("CARGO_PKG_VERSION").as_bytes());
        h = fnv(h, &exe_identity());
        let dsl = if crate::trace::dev("qc-live") { live_dsl_digest() } else { BUILT_IN_DSL_DIGEST };
        fnv(h, &dsl.to_le_bytes())
    })
}

/// The production DSL modules of the built-in copy, folded at compile time.
const BUILT_IN_DSL_DIGEST: u64 = {
    let mut h = FNV_OFFSET;
    let mut i = 0;
    while i < dsl::BUILT_IN.len() {
        let (kind, name, text) = dsl::BUILT_IN[i];
        if matches!(kind, Kind::Source) {
            h = fnv(fnv(h, name.as_bytes()), text.as_bytes());
        }
        i += 1;
    }
    h
};

/// The DSL sources as `QUENCH_DEV=qc-live` reads them, digested.
fn live_dsl_digest() -> u64 {
    dsl::modules(Kind::Source).iter().fold(FNV_OFFSET, |h, module| fnv(fnv(h, module.name.as_bytes()), module.text.as_bytes()))
}

/// The size (bytes) and modification time (nanoseconds) of the running executable, as bytes; zeros
/// when the executable cannot be inspected.
fn exe_identity() -> [u8; EXE_LEN_BYTES + EXE_TIME_BYTES] {
    let meta = std::env::current_exe().and_then(std::fs::metadata);
    let (len, mtime) = match meta {
        Ok(meta) => (meta.len(), meta.modified().ok().and_then(nanos_since_epoch).unwrap_or(0)),
        Err(_) => (0, 0),
    };
    let mut id = [0; EXE_LEN_BYTES + EXE_TIME_BYTES];
    id[..EXE_LEN_BYTES].copy_from_slice(&len.to_le_bytes());
    id[EXE_LEN_BYTES..].copy_from_slice(&mtime.to_le_bytes());
    id
}

fn nanos_since_epoch(t: std::time::SystemTime) -> Option<u128> {
    t.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_nanos())
}

pub(super) const fn fnv(h: u64, bytes: &[u8]) -> u64 {
    let mut h = h;
    let mut i = 0;
    while i < bytes.len() {
        h = (h ^ bytes[i] as u64).wrapping_mul(FNV_PRIME);
        i += 1;
    }
    h
}

/// The cache file `digest` names, with extension `ext`, or `None` when the cache is off or has no
/// directory.
pub(super) fn cache_file(digest: u64, ext: &str) -> Option<PathBuf> {
    let dir = match std::env::var_os(ENV_CACHE) {
        Some(v) if v == OFF => return None,
        Some(v) => PathBuf::from(v),
        None => default_dir()?,
    };
    Some(dir.join(format!("{LIBRARY}-{digest:016x}.{ext}")))
}

fn default_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("quench"))
}

/// The artifact stored at `path`, read into `m`, if it is there and well formed.
fn load(m: &mut Machine, path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    let artifact = read::read(&mut m.store, &text).ok()?;
    let well_formed = m.store.head(artifact).is_some_and(|h| m.store.name(h) == LIBRARY)
        && m.store.items(artifact).is_some_and(|items| items.len() == ARTIFACT_LEN);
    well_formed.then_some(artifact)
}

/// Builds the artifact in a scratch machine (a fresh boot) and writes it to `path`. `None` when
/// it cannot be written faithfully or the file cannot be written: the run then goes without.
fn build(warm: &dyn Fn(&mut Machine) -> Result<T, String>, path: &Path) -> Option<()> {
    let mut scratch = dsl::boot().ok()?;
    let installs = residual::transfer(&mut scratch, &mut Heap::new());
    let term = warm(&mut scratch).ok()?;
    let nil = scratch.store.nil;
    super::specialize(&mut scratch, term, installs, nil, &Phases::start()).ok()?;
    let text = artifact_text(&mut scratch)?;
    write_atomically(path, text.as_bytes()).ok()
}

/// The artifact of the state `m` is in after a specialization, as text that reads back unchanged.
fn artifact_text(m: &mut Machine) -> Option<String> {
    let call = m.store.app("pe-library", &[]);
    let state = crate::eval::eval(m, call).ok()?;
    let parts = m.store.items(state)?.to_vec();
    let facts = facts_term(m);
    let artifact = m.store.app(LIBRARY, &[parts[0], parts[1], parts[2], parts[3], facts, parts[4]]);
    let text = read::print(&m.store, artifact);
    let back = read::read(&mut m.store, &text).ok()?;
    (m.facts.retire_log.is_empty() && read::print(&m.store, back) == text).then_some(text)
}

/// Every fact about a symbol, as `(subject kind value)`: the residual variables' types.
fn facts_term(m: &mut Machine) -> T {
    let held: Vec<(T, String, T)> = m
        .facts
        .held()
        .filter(|&(subject, _, _)| m.store.as_sym(subject).is_some())
        .map(|(subject, kind, value)| (subject, m.store.name(kind).to_owned(), value))
        .collect();
    let items: Vec<T> = held
        .into_iter()
        .map(|(s, k, v)| {
            let kind = m.store.atom(&k);
            m.store.list(&[s, kind, v])
        })
        .collect();
    m.store.list(&items)
}

/// Writes `bytes` to `path` through a temporary file, so a concurrent run never reads half of it.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let written = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Stores the artifact's facts into the machine: its residual is printed with them.
fn assert_facts(m: &mut Machine, artifact: T) {
    let list = m.store.items(artifact).and_then(|items| items.get(FACTS_AT).copied());
    let facts = list.and_then(|list| m.store.items(list).map(<[T]>::to_vec)).unwrap_or_default();
    for fact in facts {
        let parts = m.store.items(fact).map(<[T]>::to_vec).unwrap_or_default();
        if let (&[subject, kind, value], true) = (parts.as_slice(), parts.len() == FACT_LEN)
            && m.store.as_sym(kind).is_some()
        {
            crate::fact::learn(m, subject, kind, value);
        }
    }
    let memo = items_at(m, artifact, MEMO_AT);
    let kind = m.store.atom(MEMO_KIND);
    for entry in memo {
        if let [key, name] = m.store.items(entry).unwrap_or_default() {
            crate::fact::learn(m, *key, kind, *name);
        }
    }
}

/// The items of the artifact's list at `at` (empty when absent).
fn items_at(m: &Machine, artifact: T, at: usize) -> Vec<T> {
    let list = m.store.items(artifact).and_then(|items| items.get(at).copied());
    list.and_then(|list| m.store.items(list).map(<[T]>::to_vec)).unwrap_or_default()
}

/// The run's installs once the plan is known. Each closure the artifact holds as a named
/// definition is written into its boot cell here, as the runtime closure of the library's function
/// (no store is emitted for it); the installs it does not hold are returned.
pub fn settle(m: &mut Machine, plan: &Plan, heap: &mut Heap, installs: T) -> T {
    let held = held_closures(m, plan);
    // Without the image's compiled form the program prints its own functions in its own order, so
    // the named closures are stored by the program (`pe-install-cached`) instead.
    let written = if plan.words.is_some() { held.as_slice() } else { &[] };
    for &(addr, index, func, arity) in written {
        let closure = heap.new_closure(func, arity, Box::new([]));
        let cell = m.store.int(addr);
        let word = heap.from_term(&m.store, cell);
        if let (Some(block), Ok(k)) = (heap.cell_addr(word), usize::try_from(index)) {
            heap.cell_store(block, k, closure);
        }
    }
    let held: HashSet<(i64, i64)> = items_at(m, plan.library, INSTALLS_AT)
        .into_iter()
        .filter_map(|entry| Some((int_of(m, *m.store.items(entry)?.first()?)?, int_of(m, *m.store.items(entry)?.get(1)?)?)))
        .collect();
    let rest: Vec<T> = m
        .store
        .items(installs)
        .map(<[T]>::to_vec)
        .unwrap_or_default()
        .into_iter()
        .filter(|&t| install_key(m, t).is_none_or(|key| !held.contains(&key)))
        .collect();
    m.store.list(&rest)
}

/// The artifact's installs whose closure is a named definition: `(addr, index, function, arity)`.
/// The function is the definition's index in the library, which the program restores at that index.
fn held_closures(m: &Machine, plan: &Plan) -> Vec<(i64, i64, u32, i64)> {
    let names: Vec<crate::term::Sym> = match &plan.code {
        Some(code) => code.names.clone(),
        None => definitions_of(m, plan.library).unwrap_or_default().iter().filter_map(|&d| m.store.items(d)).filter_map(|d| m.store.as_sym(*d.get(1)?)).collect(),
    };
    let entries = items_at(m, plan.library, INSTALLS_AT);
    entries
        .into_iter()
        .filter_map(|entry| {
            let &[addr, index, text, arity] = m.store.items(entry)? else { return None };
            let name = m.store.as_sym(text)?;
            let func = u32::try_from(names.iter().position(|&s| s == name)?).ok()?;
            Some((int_of(m, addr)?, int_of(m, index)?, func, int_of(m, arity)?))
        })
        .collect()
}


/// The `(addr index)` of an install term `(addr index value)`.
fn install_key(m: &Machine, t: T) -> Option<(i64, i64)> {
    match m.store.items(t)? {
        [addr, index, _] => Some((int_of(m, *addr)?, int_of(m, *index)?)),
        _ => None,
    }
}

fn int_of(m: &Machine, t: T) -> Option<i64> {
    match m.store.node(t) {
        NodeRef::Int(i) => Some(i),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::digest;

    #[test]
    fn digest_is_stable_within_a_process() {
        assert_eq!(digest(), digest());
    }
}
