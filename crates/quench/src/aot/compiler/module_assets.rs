use super::*;
use quench_node::module_assets::resolution_cmp;

/// The `files` entries, in the byte order of their paths (the order `EmbeddedModules::file`
/// searches): each module asset's bytes, which a non-UTF-8 file writes beside the catalog.
pub(super) fn write_file_assets(
    catalog: &mut fs::File,
    directory: &Path,
    assets: &ModuleAssets,
    pool: &SourcePool,
) -> Result<(), String> {
    let mut files: Vec<_> = assets.files.iter().collect();
    files.sort_by(|(a, _), (b, _)| a.as_os_str().cmp(b.as_os_str()));
    for (index, (path, file)) in files.into_iter().enumerate() {
        let bytes = asset_bytes_reference(directory, index, file, pool)?;
        let prepared = prepared_reference(file, pool);
        writeln!(
            catalog,
            "{:?} => (bytes {bytes}, {:?}, {prepared}),",
            path.to_str().ok_or("module asset path is not UTF-8")?,
            file.kind
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The Rust expression of a module asset's bytes: its text, or a file beside the catalog that a
/// non-UTF-8 asset is written to.
fn asset_bytes_reference(
    directory: &Path,
    index: usize,
    file: &super::super::ModuleFile,
    pool: &SourcePool,
) -> Result<String, String> {
    match std::str::from_utf8(&file.bytes) {
        Ok(text) => Ok(format!("{}.as_bytes()", pool.reference(text))),
        Err(_) => {
            let bytes_path = directory.join(format!("asset_{index}.bin"));
            fs::write(&bytes_path, file.bytes.as_ref()).map_err(|error| error.to_string())?;
            Ok(format!(
                "include_bytes!({:?})",
                bytes_path
                    .to_str()
                    .ok_or("native image path is not UTF-8")?
            ))
        }
    }
}

/// The Rust expression of a module asset's prepared source, if it has one.
fn prepared_reference(file: &super::super::ModuleFile, pool: &SourcePool) -> String {
    match &file.prepared {
        Some(PreparedModuleSource::Original) => {
            "Some(quench::aot::PreparedModuleSource::Original)".to_owned()
        }
        Some(PreparedModuleSource::Projected(source)) => format!(
            "Some(quench::aot::PreparedModuleSource::Projected({}))",
            pool.reference(source)
        ),
        None => "None".to_owned(),
    }
}

/// The `resolutions` entries, in the order of `resolution_cmp`: each import of a parent and
/// specifier, resolved to its target.
pub(super) fn write_resolutions(
    catalog: &mut fs::File,
    assets: &ModuleAssets,
) -> Result<(), String> {
    let mut edges = assets
        .resolutions
        .iter()
        .map(|((parent, specifier), target)| {
            Ok((
                parent.to_str().ok_or("module parent is not UTF-8")?,
                specifier.as_str(),
                target.to_str().ok_or("module target is not UTF-8")?,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    edges.sort_by(|(parent, specifier, _), (other, other_specifier, _)| {
        resolution_cmp(parent, specifier, other, other_specifier)
    });
    for (parent, specifier, target) in edges {
        writeln!(catalog, "({parent:?}, {specifier:?}) => {target:?},")
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The `views` entries: each SDK view's source.
pub(super) fn write_views(
    catalog: &mut fs::File,
    assets: &ModuleAssets,
    pool: &SourcePool,
) -> Result<(), String> {
    for ((path, key), source) in &assets.views {
        writeln!(
            catalog,
            "({:?}, {key:?}) => source {},",
            path.to_str().ok_or("SDK view path is not UTF-8")?,
            pool.reference(source)
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The `imports` entries: each referrer's specifier and its target.
pub(super) fn write_imports(catalog: &mut fs::File, assets: &ModuleAssets) -> Result<(), String> {
    for ((referrer, specifier), target) in &assets.imports {
        writeln!(catalog, "({referrer:?}, {specifier:?}) => {target:?},")
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The `modules` entries: each module's source and whether it is TypeScript.
pub(super) fn write_modules(
    catalog: &mut fs::File,
    assets: &ModuleAssets,
    pool: &SourcePool,
) -> Result<(), String> {
    for (name, (source, typescript)) in &assets.modules {
        writeln!(
            catalog,
            "{name:?} => source {}, typescript {typescript},",
            pool.reference(source)
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}
