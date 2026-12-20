//! `qx build [-o OUT]`: the runtime binary, quench. The bootstrap (the `quench-exp` beside `qx`, built by
//! cargo with it) builds the startup heap with the generated Lua compiler of `qc/gen/lua-compiler.qc` and the standard
//! library of `qc/lib/*.qc` as they are on disk (`ql::qc::disk`); that heap becomes OUT's `.qdata`, the Cranelift handlers it prints from `qc/ops` its `.qcode`. Every build writes the
//! whole binary, atomically. Each step is skipped when the content it depends on is unchanged.

use std::hash::{Hash, Hasher};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use super::session::{GEN_PATH, root};
use ql::image;

/// The binary written when no `-o` is given, under the crate root.
pub const DEFAULT_OUT: &str = "target/quench";
/// Where the steps keep their results, under the crate root.
const CACHE_DIR: &str = "target/qx-cache";
/// The prefix of every cached `.qdata` (one per content key): a new one drops the others.
const QDATA_PREFIX: &str = "qdata-";
/// The bootstrap's name beside `qx`, and the argument that makes it build an image.
const BOOTSTRAP: &str = "quench-exp";
/// An executable's permissions.
const EXECUTABLE: u32 = 0o755;

/// A step's content key: a hash of everything its result depends on.
fn key(parts: &[&[u8]]) -> String {
    let mut h = std::hash::DefaultHasher::new();
    parts.iter().for_each(|p| p.hash(&mut h));
    format!("{:016x}", h.finish())
}

fn read(p: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// `bytes` at `path`, replacing it whole: written beside it, then renamed over it.
fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    std::fs::write(&tmp, bytes).map_err(err)?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode)).map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}

/// The bootstrap executable cargo built beside this `qx`.
pub fn bootstrap() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(exe.with_file_name(BOOTSTRAP))
}

/// The generated Lua compiler's source on disk.
fn sources() -> Vec<PathBuf> {
    vec![root().join(GEN_PATH)]
}

/// Where the bootstrap writes the handlers' code (`.qcode`) beside the image `qdata`.
fn code_path(qdata: &Path) -> PathBuf {
    PathBuf::from(format!("{}{}", qdata.display(), image::layout::CODE_SUFFIX))
}

/// The `.qdata` the bootstrap `boot` builds from `sources`, cached as `cached`.
fn qdata(boot: &Path, sources: &[PathBuf], cached: &Path) -> Result<Vec<u8>, String> {
    if let Ok(bytes) = std::fs::read(cached) {
        return Ok(bytes);
    }
    let tmp = cached.with_extension(format!("tmp-{}", std::process::id()));
    let out = Command::new(boot).arg(image::IMAGE_FLAG).arg(&tmp).args(sources).output().map_err(|e| format!("{}: {e}", boot.display()))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim_end().to_string());
    }
    std::fs::rename(code_path(&tmp), code_path(cached)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, cached).map_err(|e| e.to_string())?;
    ql::qc::boot::drop_stale(cached, QDATA_PREFIX);
    read(cached)
}

/// What the handlers in `.qcode` are printed from: the op Blocks and their unfolding.
fn handler_sources() -> Result<Vec<PathBuf>, String> {
    let dir = root().join(ql::qc::algebra::OPS_DIR);
    let mut ops: Vec<PathBuf> = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.filter_map(|e| Some(e.ok()?.path())).collect();
    ops.sort();
    ops.push(root().join(ql::qc::algebra::UNFOLD));
    Ok(ops)
}

/// Builds OUT; false when it was already up to date. The image's key is the bootstrap's content
/// and the sources'; OUT's is the image's, the code's and the writer's.
pub fn build(out: &Path) -> Result<bool, String> {
    let cache = root().join(CACHE_DIR);
    std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let boot = bootstrap()?;
    let boot_bytes = read(&boot)?;
    let sources = sources();
    let library = ql::qc::native::stdlib::SOURCES.iter().map(|(p, _)| root().join(p));
    let texts = sources.iter().cloned().chain(library).chain(handler_sources()?).map(|p| read(&p)).collect::<Result<Vec<_>, _>>()?;
    let seed = read(&root().join(ql::qc::boot::SEED_PATH))?;
    let parts: Vec<&[u8]> = [boot_bytes.as_slice(), seed.as_slice()].into_iter().chain(texts.iter().map(Vec::as_slice)).collect();
    let qdata_key = key(&parts);
    // OUT also depends on the writer: this `qx`.
    let qx = read(&std::env::current_exe().map_err(|e| e.to_string())?)?;
    let built = key(&[qdata_key.as_bytes(), &qx]);
    let stamp = cache.join(format!("out-{}", key(&[out.as_os_str().as_encoded_bytes()])));
    if out.exists() && std::fs::read_to_string(&stamp).is_ok_and(|k| k == built) {
        return Ok(false);
    }
    let cached = cache.join(format!("{QDATA_PREFIX}{qdata_key}"));
    let qdata = qdata(&boot, &sources, &cached)?;
    let code = read(&code_path(&cached))?;
    let exe = image::executable(&boot_bytes, &code, &qdata)?;
    write_atomic(out, &exe, EXECUTABLE)?;
    sign(out)?;
    std::fs::write(&stamp, &built).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Signs `out` ad hoc on macOS: the image appended to it breaks the executable's signature, and
/// Apple Silicon runs no unsigned or altered executable.
fn sign(out: &Path) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    let status = Command::new("codesign").args(["-s", "-", "-f"]).arg(out).status().map_err(|e| format!("codesign: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("codesign {}: {status}", out.display())) }
}

/// OUT from `-o OUT`, or the default.
pub fn out_path(args: &[String]) -> PathBuf {
    match args {
        [flag, out, ..] if flag == "-o" => PathBuf::from(out),
        _ => root().join(DEFAULT_OUT),
    }
}

pub fn command(args: &[String]) -> Result<(), String> {
    let out = out_path(args);
    let start = Instant::now();
    let fresh = build(&out)?;
    let state = if fresh { "built" } else { "up to date" };
    println!("{state} {} in {} ms", out.display(), start.elapsed().as_millis());
    Ok(())
}
