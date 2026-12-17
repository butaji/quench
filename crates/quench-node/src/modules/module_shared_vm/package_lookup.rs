//! Package resolution for `find_package_json`: the base a specifier resolves from, and the
//! `package.json` each kind of specifier names.

use super::resolution_errors::{module_not_found, package_not_found, unsupported_resolve_request};
use super::*;
use crate::modules::node_errors_shared_vm::{ensure, ensure_built};

pub(super) fn find_specifier_package(
    context: &mut NativeContext<'_>,
    specifier: &str,
    base_path: Option<&PackageBase>,
) -> Result<Option<PathBuf>, RootedError> {
    use crate::host::shared_vm::Specifier;
    let Some(base_path) = base_path else {
        return Err(unsupported_resolve_request(context, specifier)?);
    };
    match Specifier::classify(specifier) {
        Specifier::Absolute => {
            let path = PathBuf::from(specifier);
            ensure_built(path.exists(), || {
                module_not_found(context, &path, Some(&base_path.path))
            })?;
            Ok(package_scope(&path))
        }
        Specifier::Bare => match resolve_package_json(base_path, specifier) {
            Some(path) => Ok(Some(path)),
            None => Err(package_not_found(context, specifier, &base_path.path)?),
        },
        Specifier::Relative | Specifier::FileUrl => {
            let base_dir = if base_path.is_directory {
                base_path.path.clone()
            } else {
                base_path
                    .path
                    .parent()
                    .unwrap_or(&base_path.path)
                    .to_path_buf()
            };
            let resolved = base_dir.join(specifier);
            if resolved.exists() {
                Ok(package_scope(&resolved))
            } else {
                Err(module_not_found(context, &resolved, Some(&base_path.path))?)
            }
        }
    }
}

pub(super) enum BasePathError {
    InvalidUrl,
    InvalidScheme,
}

pub(super) struct PackageBase {
    pub(super) path: PathBuf,
    is_directory: bool,
}

pub(super) fn find_package_base(base: &str) -> Result<PackageBase, BasePathError> {
    if has_url_scheme(base) {
        let url = url::Url::parse(base).map_err(|_| BasePathError::InvalidUrl)?;
        if url.scheme() != "file" {
            return Err(BasePathError::InvalidScheme);
        }
        return Ok(PackageBase {
            path: url.to_file_path().map_err(|_| BasePathError::InvalidUrl)?,
            is_directory: url.path().ends_with('/'),
        });
    }
    let path = PathBuf::from(base);
    ensure(path.is_absolute(), || BasePathError::InvalidUrl)?;
    Ok(PackageBase {
        path,
        is_directory: base.ends_with(std::path::MAIN_SEPARATOR),
    })
}

pub(super) fn file_url_path(value: &str) -> Option<PathBuf> {
    let url = url::Url::parse(value).ok()?;
    (url.scheme() == "file")
        .then(|| url.to_file_path().ok())
        .flatten()
}

pub(super) fn has_url_scheme(value: &str) -> bool {
    value.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
    })
}

fn resolve_package_json(base: &PackageBase, specifier: &str) -> Option<PathBuf> {
    let package_name = if specifier.starts_with('@') {
        let mut parts = specifier.split('/');
        let scope = parts.next()?;
        let name = parts.next()?;
        format!("{scope}/{name}")
    } else {
        specifier.split('/').next()?.to_owned()
    };
    let mut directory = if base.is_directory {
        base.path.clone()
    } else {
        base.path.parent()?.to_path_buf()
    };
    loop {
        let package = directory.join("node_modules").join(&package_name);
        let manifest = package.join("package.json");
        if manifest.is_file() {
            return Some(manifest);
        }
        if !directory.pop() {
            return None;
        }
    }
}

pub(super) fn package_scope(path: &std::path::Path) -> Option<PathBuf> {
    let mut directory = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()?.to_path_buf()
    };
    loop {
        let manifest = directory.join("package.json");
        if manifest.is_file() {
            return Some(manifest);
        }
        if !directory.pop() {
            return None;
        }
    }
}
