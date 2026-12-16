//! The shared object cache (`QUENCH_STENCIL_CACHE`): the shard objects other builds made under their keys, and the copy
//! of a built object into it.

use super::*;
use quench_stack::lazy::{Block, SharedLazy};
use std::convert::Infallible;

/// Copies a completed artifact into the shared cache: beside its final name, then renamed, so a reader in another build
/// never sees half an artifact. A failure leaves the cache without it. The copy to the cache runs after this script, from
/// a local copy named by the cache entry (which a later build cannot overwrite with other contents): a write to the
/// cache's network mount can block for tens of seconds, which held the shard's worker and the build's tail.
pub(super) fn publish(
    out: &Path,
    targets: &[&Path],
    stage: impl FnOnce(&Path) -> std::io::Result<()>,
) {
    let Some(name) = targets.first().and_then(|path| path.file_name()) else {
        return;
    };
    let mut name = name.to_owned();
    name.push(format!(".{}", std::process::id()));
    let staged = out.join("publish").join(name);
    if fs::create_dir_all(staged.parent().unwrap()).is_err() || stage(&staged).is_err() {
        return;
    }
    let script = r#"
        src="$1"; part="$2.$$.part"; shift
        for dest do cp "$src" "$part" && mv "$part" "$dest"; done
        rm -f "$part" "$src"
    "#;
    let detached = Command::new("sh")
        .args(["-c", script, "publish"])
        .arg(&staged)
        .args(targets)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if detached.is_err() {
        let _ = fs::remove_file(&staged);
    }
}

/// Environment variable naming a directory of shard objects shared between builds (other target dirs, other
/// machines on a shared mount), each under its shard key; empty turns the shared cache off.
pub(super) const SHARED_CACHE_VAR: &str = "QUENCH_STENCIL_CACHE";

/// The shared cache where `SHARED_CACHE_VAR` is unset: the project's shared mount, where it exists.
pub(super) const SHARED_CACHE_DEFAULT: &str = "/mnt/project-files/research/stencil-cache/ir";

/// The shared object cache, if any. An object there was built from exactly the inputs its key names (the key covers
/// the toolchain, the target, every argument and the IR its rows reach, `cache`), so any build with the same key may
/// take it in place of running rustc. It is asked only for a shard this build's own store lacks.
/// The shared cache directory, resolved once.
struct SharedDir;

impl Block for SharedDir {
    type Source = ();
    type Ready = Option<PathBuf>;
    type Ctx<'c> = ();
    type Error = Infallible;

    fn materialize((): &(), (): ()) -> Result<Option<PathBuf>, Infallible> {
        Ok(shared_cache_dir())
    }
}

pub(super) fn shared_cache() -> Option<&'static Path> {
    static DIR: SharedLazy<SharedDir> = SharedLazy::new(());
    DIR.demand(())
        .unwrap_or_else(|never| match *never {})
        .as_deref()
}

pub(super) fn shared_cache_dir() -> Option<PathBuf> {
    let dir = match env::var_os(SHARED_CACHE_VAR) {
        Some(dir) if dir.is_empty() => return None,
        Some(dir) => PathBuf::from(dir),
        None if Path::new(SHARED_CACHE_DEFAULT)
            .parent()
            .is_some_and(Path::is_dir) =>
        {
            PathBuf::from(SHARED_CACHE_DEFAULT)
        }
        None => return None,
    };
    fs::create_dir_all(&dir).ok()?;
    Some(dir)
}
