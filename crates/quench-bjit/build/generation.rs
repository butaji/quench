//! A local proof that the installed tables are the checked projection of
//! these objects. No row data is copied into the proof or shared across builds.

use super::*;
use quench_stencil_key::file_digest;

pub(super) struct Generation<'a> {
    out: &'a Path,
    table: &'a Path,
    aliases: &'a Aliases,
    stamp: PathBuf,
}

impl<'a> Generation<'a> {
    pub(super) fn new(out: &'a Path, table: &'a Path, aliases: &'a Aliases) -> Self {
        Self { out, table, aliases, stamp: out.join("checked-tables") }
    }

    fn digest(&self, libraries: &[Library]) -> Option<[u8; 16]> {
        let mut hash = fnv::Fnv128::new();
        hash.field(self.out.as_os_str().as_encoded_bytes());
        for var in ["TARGET", "CARGO_CFG_TARGET_VENDOR", "CARGO_CFG_TARGET_ARCH", "CARGO_CFG_TARGET_OS"] {
            hash.field(env::var(var).unwrap_or_default().as_bytes());
        }
        // The executable includes the object readers, checks and layout rules.
        hash.field(&file_digest(&env::current_exe().ok()?).ok()?);
        hash.field(&self.aliases.digest());
        hash.field(&file_digest(self.table).ok()?);
        for library in libraries {
            let (name, jobs) = (library.name, &library.jobs);
            hash.field(name.as_bytes());
            hash.field(&jobs.len().to_le_bytes());
            for job in jobs {
                hash.field(&file_digest(&job.selected_object()?).ok()?);
            }
            let (parts, sizes) = columns::paths(self.out, name);
            for (_, path) in parts {
                hash.field(&file_digest(&path).ok()?);
            }
            hash.field(&file_digest(&sizes).ok()?);
        }
        Some(hash.0.to_le_bytes())
    }

    pub(super) fn unchanged(&self, libraries: &[Library]) -> bool {
        fs::read(&self.stamp).is_ok_and(|prior| {
            self.digest(libraries).is_some_and(|current| prior == current)
        })
    }

    /// Even when the projection survives an edit, promote any rollback
    /// through normal resolution so the next edit retains the right object.
    pub(super) fn reuse(&self, libraries: &mut [Library], keep: &mut Retained) -> bool {
        if !self.stamp.is_file() {
            return false;
        }
        for library in &mut *libraries {
            library.prepare();
        }
        if !self.unchanged(libraries) {
            return false;
        }
        for library in libraries {
            library.reuse(keep);
        }
        true
    }

    pub(super) fn record(&self, libraries: &mut [Library]) {
        for library in &mut *libraries {
            for job in &mut library.jobs {
                job.refresh();
            }
        }
        if let Some(digest) = self.digest(libraries) {
            let _ = build_write::write_if_changed(&self.stamp, digest);
        }
    }
}
