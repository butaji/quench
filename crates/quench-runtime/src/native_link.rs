//! Host-neutral native executable publication, available only in compiler builds.

mod exports;
mod footprint;
mod link;
mod payload;
pub use exports::{DynamicInterface, ExportPolicy};
pub use footprint::NativeImageFootprint;
pub use link::{NativeLinkAudit, NativeSupport, checked_output};
pub use payload::{PayloadReduction, remove_offline_symbols};

/// The little-endian 32-bit word of each symbol of `executable` whose name holds `marker`:
/// statics the linker kept because the code it kept refers to them.
/// Bytes in the little-endian word that each mark symbol names.
const MARK_WORD_BYTES: usize = 4;

pub fn marked_words(executable: &std::path::Path, marker: &str) -> Result<Vec<u32>, String> {
    use object::{Object, ObjectSection, ObjectSymbol};
    let bytes =
        std::fs::read(executable).map_err(|error| format!("{}: {error}", executable.display()))?;
    let file = object::File::parse(&*bytes).map_err(|error| error.to_string())?;
    let mut words = Vec::new();
    for symbol in file
        .symbols()
        .filter(|symbol| symbol.name().is_ok_and(|name| name.contains(marker)))
    {
        let Some(index) = symbol.section_index() else {
            continue;
        };
        let section = file
            .section_by_index(index)
            .map_err(|error| error.to_string())?;
        let data = section.data().map_err(|error| error.to_string())?;
        let offset = usize::try_from(symbol.address() - section.address())
            .map_err(|error| error.to_string())?;
        let word = data.get(offset..offset + MARK_WORD_BYTES).ok_or_else(|| {
            format!(
                "mark {} lies outside its section",
                symbol.name().unwrap_or("?")
            )
        })?;
        let mut bytes = [0u8; MARK_WORD_BYTES];
        bytes.copy_from_slice(word);
        words.push(u32::from_le_bytes(bytes));
    }
    Ok(words)
}

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

pub const CATALOG_FILENAME: &str = "catalog.rs";
pub const REQUIRED_EXPORTS_FILENAME: &str = "required_exports.txt";

/// Compiler-emitted objects and catalog, plus exports owned by the embedding host.
pub struct NativeImageInputs {
    directory: PathBuf,
    objects: Vec<PathBuf>,
    host_exports: BTreeSet<String>,
    bootstrap: Option<PathBuf>,
    /// The residual object the image runs before its engine, as `quench` runs a script: its entry
    /// is `quench_residual_main`, and a failed check restarts the run as the engine's.
    residual: Option<PathBuf>,
    /// No dynamic interface: nothing the image runs loads native code, so it links its C
    /// runtime statically and exports nothing (`NativeImageInputs::self_contained`).
    self_contained: bool,
}

impl NativeImageInputs {
    pub fn new(directory: PathBuf, objects: Vec<PathBuf>, host_exports: BTreeSet<String>) -> Self {
        Self {
            directory,
            objects,
            host_exports,
            bootstrap: None,
            residual: None,
            self_contained: false,
        }
    }
    /// An image whose program loads no native addon: it needs no host exports (Node-API's are
    /// what keep that implementation linked) and no dynamic loader, so on Linux it links its C
    /// runtime statically (no `ld.so` relocation at start, no shared libc pages).
    pub fn self_contained(mut self) -> Self {
        self.host_exports.clear();
        self.self_contained = true;
        self
    }
    pub fn is_self_contained(&self) -> bool {
        self.self_contained
    }
    pub fn with_bootstrap(mut self, bootstrap: PathBuf) -> Self {
        self.bootstrap = Some(bootstrap);
        self
    }
    pub fn with_residual(mut self, residual: PathBuf) -> Self {
        self.residual = Some(residual);
        self
    }
    pub fn catalog(&self) -> PathBuf {
        self.directory.join(CATALOG_FILENAME)
    }
    pub fn required_exports(&self) -> PathBuf {
        self.directory.join(REQUIRED_EXPORTS_FILENAME)
    }
    pub fn objects(&self) -> impl Iterator<Item = &Path> {
        self.objects
            .iter()
            .chain(&self.residual)
            .map(PathBuf::as_path)
    }
}
