//! `qx build [-o OUT]`: QX compiles the op handlers once and freezes
//! each language in its own startup heap. The runner only adopts the image.

use std::hash::{Hash, Hasher};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use super::session::{GEN_PATH, root};
use ql::image::{self, Language};
use ql::qc::algebra::{self, Stamp};
use ql::value::Value;

/// The binary written when no `-o` is given, under the crate root.
pub const DEFAULT_OUT: &str = "target/quench";
/// Where the steps keep their results, under the crate root.
const CACHE_DIR: &str = "target/qx-cache";
/// The prefix of every cached `.qdata` (one per content key): a new one drops the others.
const QDATA_PREFIX: &str = "qdata-";
/// The bootstrap's name beside `qx`.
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

pub const WORKER: &str = "--build-image";

/// Isolate each fixed-address arena and its VM globals from the other builds.
pub fn snapshot(args: &[String]) -> Result<(), String> {
    let [path, lang, code] = args else { return Err("expected image path, language and code".into()) };
    let language = Language::ALL.into_iter().find(|l| l.extension() == lang).ok_or("unknown language")?;
    #[cfg(feature = "clif")]
    {
        let base = image::layout::QCODE_BASE;
        ql::clif::map_image(base, &read(Path::new(code))?)?;
        // SAFETY: QX emitted these handlers for the fixed image address.
        unsafe { ql::vm::clif::adopt(base, false)? };
    }
    #[cfg(not(feature = "clif"))]
    return Err(format!("cannot freeze {language:?} at {path} without clif ({code})"));
    #[cfg(feature = "clif")]
    {
        let alloc = &crate::ALLOC;
        let data = match language {
            Language::Qc => image::snapshot::build(alloc, ql::qc::boot::startup),
            Language::Js => image::snapshot::build(alloc, ql::js::prepare_image()?),
            Language::Lua => image::snapshot::build(alloc, || {
                Ok((ql::lua::load::startup(&ql::qc::algebra::source(GEN_PATH)?)?, Value::NIL))
            }),
        }?;
        std::fs::write(path, data).map_err(|e| e.to_string())
    }
}

/// A worker reads sources separately from the cache lookup. Check the
/// original stamps before publishing, even if an edit was reverted mid-build.
struct HeapInputs {
    language: Language,
    key: String,
    files: Vec<(&'static str, Stamp)>,
}

impl HeapInputs {
    fn read(language: Language, code: &str) -> Result<Self, String> {
        let mut paths = ql::qc::native::stdlib::SOURCES.iter().map(|(p, _)| *p).collect::<Vec<_>>();
        paths.push(ql::qc::boot::SEED_PATH);
        match language {
            Language::Qc => {}
            Language::Js => paths.extend(ql::js::projection_inputs()),
            Language::Lua => paths.push(GEN_PATH),
        }
        let mut h = std::hash::DefaultHasher::new();
        code.hash(&mut h);
        let mut files = Vec::new();
        for path in paths {
            files.push((path, algebra::stamp(path)?));
            read(&root().join(path))?.hash(&mut h);
        }
        Ok(Self { language, key: format!("{:016x}", h.finish()), files })
    }

    fn verify(&self) -> Result<(), String> {
        for &(path, stamp) in &self.files {
            if algebra::stamp(path)? != stamp {
                return Err(format!("{path} changed during image generation, discarding the incomplete build"));
            }
        }
        Ok(())
    }
}

/// The startup heap QX builds for one language.
fn qdata(qx: &Path, cache: &Path, inputs: &HeapInputs, code: &Path) -> Result<Vec<u8>, String> {
    let lang = inputs.language.extension();
    let prefix = format!("{QDATA_PREFIX}{lang}-");
    let cached = cache.join(format!("{prefix}{}", inputs.key));
    if let Ok(bytes) = std::fs::read(&cached) {
        return Ok(bytes);
    }
    let tmp = cached.with_extension(format!("tmp-{}", std::process::id()));
    let out = Command::new(qx).arg(WORKER).arg(&tmp).arg(lang).arg(code).output().map_err(|e| format!("{}: {e}", qx.display()))?;
    if !out.status.success() {
        return Err(format!("{lang} image ({}): {}", out.status, String::from_utf8_lossy(&out.stderr).trim_end()));
    }
    if let Err(e) = inputs.verify() {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, &cached).map_err(|e| e.to_string())?;
    ql::qc::boot::drop_stale(&cached, &prefix);
    read(&cached)
}

/// Held until the owning build returns. Profile cleanup cannot unlink a
/// worker's input, and writers of the same output publish one matching stamp.
fn lock(path: &Path) -> Result<std::fs::File, String> {
    let file = std::fs::File::options().create(true).append(true).open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    file.lock().map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(file)
}

/// Build one image per input set. Profiles keep independent intermediate
/// files, while the output stamp is shared across profiles.
pub fn build(out: &Path) -> Result<bool, String> {
    let worker = std::env::current_exe().map_err(|e| e.to_string())?;
    let stamps = root().join(CACHE_DIR);
    let cache = stamps.join(key(&[worker.as_os_str().as_encoded_bytes()]));
    std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let _profile = lock(&cache.join("build.lock"))?;
    let boot_bytes = read(&bootstrap()?)?;
    let qx = read(&worker)?;
    let ops = ql::qc::algebra::handler_sources()?;
    let unfold = read(&root().join(ql::qc::algebra::UNFOLD))?;
    let parts: Vec<_> = [qx.as_slice(), boot_bytes.as_slice(), unfold.as_slice()].into_iter().chain(ops.iter().map(Vec::as_slice)).collect();
    let code_key = key(&parts);
    let code_path = cache.join(format!("handlers-{code_key}{}", image::layout::CODE_SUFFIX));
    let code = if code_path.exists() {
        read(&code_path)?
    } else {
        #[cfg(not(feature = "clif"))]
        return Err("qx build requires clif".into());
        #[cfg(feature = "clif")]
        {
            let bytes = ql::vm::clif::emit(&ops, image::layout::QCODE_BASE)?;
            write_atomic(&code_path, &bytes, 0o644)?;
            ql::qc::boot::drop_stale(&code_path, "handlers-");
            bytes
        }
    };
    let inputs = Language::ALL.into_iter().map(|lang| HeapInputs::read(lang, &code_key)).collect::<Result<Vec<_>, _>>()?;
    let built = key(&inputs.iter().map(|i| i.key.as_bytes()).collect::<Vec<_>>());
    let absolute = std::path::absolute(out).map_err(|e| e.to_string())?;
    let stamp = stamps.join(format!("out-{}", key(&[absolute.as_os_str().as_encoded_bytes()])));
    let _output = lock(&stamp.with_extension("lock"))?;
    if out.exists() && std::fs::read_to_string(&stamp).is_ok_and(|k| k == built) {
        return Ok(false);
    }
    let heaps = inputs.iter().map(|i| {
        qdata(&worker, &cache, i, &code_path).map(|data| (i.language, data))
    }).collect::<Result<Vec<_>, _>>()?;
    inputs.iter().try_for_each(HeapInputs::verify)?;
    let exe = image::executable(&boot_bytes, &code, &heaps)?;
    write_atomic(out, &exe, EXECUTABLE)?;
    sign(out)?;
    std::fs::write(&stamp, built).map_err(|e| e.to_string())?;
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
    if !args.is_empty() && !matches!(args, [flag, _] if flag == "-o") {
        return Err("usage: qx build [-o OUT]".into());
    }
    let out = out_path(args);
    let start = Instant::now();
    let fresh = build(&out)?;
    let state = if fresh { "built" } else { "up to date" };
    println!("{state} {} in {} ms", out.display(), start.elapsed().as_millis());
    Ok(())
}
