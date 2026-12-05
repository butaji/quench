//! Where an ES import loads from. A specifier's form, the file URL it names, that URL's disk
//! path and the module's name are functions of text alone; the guest's working directory,
//! the process's, the resolver, real paths and the directory probe are the effects, each read
//! once at the edge of `NodeHost::import_location`.

use super::{ImportLocation, NodeHost, commonjs, esm_errors, with_import_resolver};
use quench_runtime::{ModuleLoadError, ModuleLoadErrorKind};
use std::path::{Path, PathBuf};
use url::Url;

/// How a module specifier names its target, read from its text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Specifier {
    /// `file:...`, case-insensitively.
    FileUrl,
    /// A filesystem-absolute path (starting with `/` or platform-absolute).
    Absolute,
    /// `.`, `..`, `./...`, or `../...`.
    Relative,
    /// Anything else (a package name or builtin).
    Bare,
}

pub(crate) const FILE_SCHEME: &str = "file:";

impl Specifier {
    pub(crate) fn classify(specifier: &str) -> Self {
        if specifier
            .get(..FILE_SCHEME.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(FILE_SCHEME))
        {
            Self::FileUrl
        } else if specifier.starts_with('/') || Path::new(specifier).is_absolute() {
            Self::Absolute
        } else if matches!(specifier, "." | "..")
            || specifier.starts_with("./")
            || specifier.starts_with("../")
        {
            Self::Relative
        } else {
            Self::Bare
        }
    }
}

/// An import referrer's file URL, when it is one, and its path: Node resolves filesystem
/// specifiers as URLs before accessing a file.
pub(crate) fn referrer_location(referrer: &str) -> Result<(Option<Url>, PathBuf), ModuleLoadError> {
    let Some(url) = referrer
        .starts_with(FILE_SCHEME)
        .then(|| Url::parse(referrer))
        .transpose()
        .map_err(|error| error.to_string())?
    else {
        return Ok((None, PathBuf::from(referrer)));
    };
    let path = url
        .to_file_path()
        .map_err(|_| "invalid file URL referrer".to_owned())?;
    Ok((Some(url), path))
}

/// Whether a referrer is a synthetic script name (`[eval1]`, `<stdin>`), whose imports Node
/// resolves from the guest's `process.cwd()`.
fn is_synthetic(referrer: &str, url: Option<&Url>) -> bool {
    url.is_none() && (referrer.starts_with('<') || referrer.starts_with('['))
}

/// The file URL a specifier names (none for a bare one); `base` yields the referrer's URL.
fn specifier_url(
    specifier: &str,
    kind: Specifier,
    base: impl FnOnce() -> Result<Url, ModuleLoadError>,
) -> Result<Option<Url>, ModuleLoadError> {
    match kind {
        Specifier::FileUrl => Ok(Some(
            Url::parse(specifier).map_err(|error| error.to_string())?,
        )),
        Specifier::Absolute => Ok(Some(
            base()?.join(specifier).map_err(|error| error.to_string())?,
        )),
        Specifier::Relative
            if specifier.starts_with("./") || specifier.starts_with("../") =>
        {
            Ok(Some(
                base()?.join(specifier).map_err(|error| error.to_string())?,
            ))
        }
        Specifier::Relative | Specifier::Bare => Ok(None),
    }
}

/// A file URL's disk path; a URL whose path encodes a separator names none.
fn url_path(url: &Url) -> Result<PathBuf, ModuleLoadError> {
    let encoded = url.path().to_ascii_lowercase();
    if encoded.contains("%2f") || (cfg!(windows) && encoded.contains("%5c")) {
        return Err("File URL path must not include encoded path separators".into());
    }
    url.to_file_path()
        .map_err(|_| "invalid file module URL".to_owned().into())
}

/// The module's name: its path, or its canonical file URL keeping the query and fragment the
/// import's URL carries, which belong to the module's identity.
fn module_name(path: &Path, file_url: Option<&Url>) -> Result<String, ModuleLoadError> {
    fn nonempty(value: Option<&str>) -> Option<&str> {
        value.filter(|value| !value.is_empty())
    }
    let Some(original) = file_url
        .filter(|url| nonempty(url.query()).is_some() || nonempty(url.fragment()).is_some())
    else {
        return Ok(path.to_string_lossy().into_owned());
    };
    let mut canonical =
        Url::from_file_path(path).map_err(|_| "invalid canonical module path".to_owned())?;
    canonical.set_query(nonempty(original.query()));
    canonical.set_fragment(nonempty(original.fragment()));
    Ok(canonical.to_string())
}

/// The referrer's file URL: its own, or its path's, made absolute against the process's
/// working directory.
fn referrer_url(url: Option<Url>, path: &Path) -> Result<Url, ModuleLoadError> {
    if let Some(url) = url {
        return Ok(url);
    }
    let absolute = match path.is_absolute() {
        true => path.to_path_buf(),
        false => std::env::current_dir()
            .map_err(|error| error.to_string())?
            .join(path),
    };
    Url::from_file_path(absolute).map_err(|_| "invalid file module referrer".to_owned().into())
}

/// A bare specifier's file, as the resolver finds it from `base`; none when it names no file.
fn resolve_bare(
    base: &Path,
    specifier: &str,
    referrer_path: &Path,
) -> Result<Option<PathBuf>, ModuleLoadError> {
    with_import_resolver(|resolver| {
        match commonjs::resolve_kept(resolver, |resolver| resolver.resolve(base, specifier)) {
            Ok(resolution) => Ok(Some(resolution.full_path())),
            Err(oxc_resolver::ResolveError::Specifier(_)) => Ok(None),
            Err(error) => Err(esm_errors::unresolved(
                resolver,
                error,
                specifier,
                base,
                referrer_path,
            )),
        }
    })
}

/// `ERR_UNSUPPORTED_DIR_IMPORT` for a directory, suggesting its package's `main` file.
fn directory_import(directory: &Path, referrer: &str) -> ModuleLoadError {
    let mut message = format!(
        "Directory import '{}' is not supported resolving ES modules imported from {referrer}",
        directory.display()
    );
    if let Some(suggestion) = directory_suggestion(directory) {
        message.push_str(&format!("\nDid you mean to import \"{suggestion}\"?"));
    }
    ModuleLoadError::new(
        ModuleLoadErrorKind::Error,
        crate::modules::codes::UNSUPPORTED_DIR_IMPORT,
        message,
    )
}

/// The file URL of a directory's package `main`, with Node's extension probe.
fn directory_suggestion(directory: &Path) -> Option<String> {
    let manifest = std::fs::read_to_string(directory.join("package.json")).ok()?;
    let package = serde_json::from_str::<serde_json::Value>(&manifest).ok()?;
    let target = directory.join(package.get("main")?.as_str()?);
    let candidates = match target.extension() {
        Some(_) => vec![target],
        None => ["js", "mjs", "cjs", "json"]
            .into_iter()
            .map(|extension| target.with_extension(extension))
            .collect(),
    };
    let found = candidates
        .into_iter()
        .find(|candidate| candidate.is_file())?;
    Url::from_file_path(found).ok().map(|url| url.to_string())
}

impl NodeHost {
    /// Where an import of `specifier` from `referrer` loads from: the file and the module's
    /// name, which keeps a file URL's query and fragment.
    pub(super) fn import_location(
        &mut self,
        referrer: &str,
        specifier: &str,
        from_require: bool,
    ) -> Result<Option<ImportLocation>, ModuleLoadError> {
        let (referrer_file_url, referrer_path) = self.referrer_path(referrer)?;
        let base = referrer_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let file_url = specifier_url(specifier, Specifier::classify(specifier), || {
            referrer_url(referrer_file_url, &referrer_path)
        })?;
        let path = match &file_url {
            Some(url) => Some(url_path(url)?),
            None => commonjs::exact_file_path(&base, specifier),
        };
        let path = match path {
            Some(path) => path,
            None => match resolve_bare(&base, specifier, &referrer_path)? {
                Some(path) => path,
                None => return Ok(None),
            },
        };
        let path = self.real_path(path);
        if path.is_dir() {
            return Err(directory_import(&path, referrer));
        }
        if let Some(error) =
            esm_errors::unloadable(&path, from_require, self.esm_required.contains(&path))
        {
            return Err(error);
        }
        let name = module_name(&path, file_url.as_ref())?;
        Ok(Some(ImportLocation { path, name }))
    }

    /// The referrer's URL and path, a synthetic referrer's taken under the guest's cwd.
    fn referrer_path(&self, referrer: &str) -> Result<(Option<Url>, PathBuf), ModuleLoadError> {
        let (url, path) = referrer_location(referrer)?;
        if !is_synthetic(referrer, url.as_ref()) {
            return Ok((url, path));
        }
        let cwd = self.shared_state.borrow().cwd.clone();
        Ok((
            url,
            cwd.query_path()
                .map_err(|error| error.to_string())?
                .join(referrer),
        ))
    }
}
