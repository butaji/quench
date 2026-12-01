use super::*;

/// The directory a support library sits in, for its `-L dependency=` path (`what` names it in
/// the error).
pub(super) fn parent_dir(path: &Path, what: &str) -> Result<PathBuf, String> {
    path.parent()
        .ok_or_else(|| format!("{what} has no parent"))
        .map(Path::to_path_buf)
}

pub(super) fn requires_rust_lto(library: &Path) -> Result<bool, String> {
    use std::io::Read;
    let members = checked_output(
        Command::new("ar").arg("t").arg(library),
        "support archive inspection",
    )?;
    let members = String::from_utf8(members).map_err(|error| error.to_string())?;
    let member = members
        .lines()
        .find(|name| name.ends_with(".rcgu.o"))
        .ok_or("support archive has no Rust code object")?;
    let mut child = Command::new("ar")
        .arg("p")
        .arg(library)
        .arg(member)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let mut body = child.stdout.take().ok_or("archive reader has no output")?;
    let mut magic = [0; size_of::<u32>()];
    let header = body.read_exact(&mut magic);
    // Drain rather than allocating a potentially large bitcode member.
    let drained = std::io::copy(&mut body, &mut std::io::sink());
    let result = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if !result.status.success() {
        return Err(format!(
            "support archive inspection: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    header.map_err(|error| error.to_string())?;
    drained.map_err(|error| error.to_string())?;
    Ok(matches!(
        magic,
        LLVM_RAW_BITCODE_MAGIC | LLVM_WRAPPED_BITCODE_MAGIC
    ))
}

/// The rlib of a reported layer crate (`quench_runtime_engine`, `quench_layers`,
/// `quench_alloc`), selected by Cargo's own artifact identity; none for any other crate.
pub(super) fn layer_library(artifact: &Value, name: &str) -> Result<Option<PathBuf>, String> {
    if !matches!(
        name,
        "quench_runtime_engine" | "quench_layers" | "quench_alloc"
    ) {
        return Ok(None);
    }
    let files = artifact["filenames"]
        .as_array()
        .ok_or("Cargo artifact has no files")?;
    let file = files.iter().filter_map(Value::as_str).find(|file| {
        Path::new(file)
            .extension()
            .is_some_and(|extension| extension == "rlib")
    });
    let Some(file) = file else {
        return Ok(None);
    };
    exact_dependency(Path::new(file), name, files).map(Some)
}

pub(super) fn exact_dependency(
    file: &Path,
    name: &str,
    reported_files: &[Value],
) -> Result<PathBuf, String> {
    let parent = file.parent().ok_or("Cargo rlib has no parent")?;
    if parent.file_name().is_some_and(|name| name == "deps") {
        fs::metadata(file).map_err(|error| error.to_string())?;
        return Ok(file.to_owned());
    }
    // Cargo reports the hashed metadata sibling of a top-level library. Use
    // that identity, which survives another feature build replacing the alias.
    let prefix = format!("lib{name}-");
    if let Some(library) = reported_rlib(reported_files, name, &prefix)? {
        return Ok(library);
    }
    // Cargo's top-level copy can be replaced by the producer build. Resolve it
    // immediately to the exact dependency artifact, comparing bytes, not hashes.
    let bytes = fs::read(file).map_err(|error| error.to_string())?;
    let mut matches = identical_rlibs(parent, &prefix, &bytes)?;
    if matches.len() != 1 {
        return Err(format!(
            "cannot identify one exact {name} dependency artifact"
        ));
    }
    Ok(matches.remove(0))
}

/// The rlib beside the one metadata file Cargo reported for `name` in `deps`, if it reported one.
fn reported_rlib(
    reported_files: &[Value],
    name: &str,
    prefix: &str,
) -> Result<Option<PathBuf>, String> {
    let mut reported = reported_files
        .iter()
        .filter_map(Value::as_str)
        .map(Path::new)
        .filter(|path| {
            path.parent()
                .is_some_and(|parent| parent.file_name().is_some_and(|part| part == "deps"))
                && path
                    .file_name()
                    .is_some_and(|file| file.to_string_lossy().starts_with(prefix))
                && path
                    .extension()
                    .is_some_and(|extension| extension == "rmeta")
        });
    let Some(metadata) = reported.next() else {
        return Ok(None);
    };
    if reported.next().is_some() {
        return Err(format!("ambiguous {name} dependency metadata"));
    }
    let library = metadata.with_extension("rlib");
    fs::metadata(&library).map_err(|error| format!("{}: {error}", library.display()))?;
    Ok(Some(library))
}

/// The `prefix` rlibs in `parent/deps` whose bytes are exactly `bytes`.
fn identical_rlibs(parent: &Path, prefix: &str, bytes: &[u8]) -> Result<Vec<PathBuf>, String> {
    let mut matches = Vec::new();
    for entry in fs::read_dir(parent.join("deps")).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path
            .file_name()
            .is_some_and(|file| file.to_string_lossy().starts_with(prefix))
            && path
                .extension()
                .is_some_and(|extension| extension == "rlib")
            && fs::metadata(&path)
                .map_err(|error| error.to_string())?
                .len()
                == bytes.len() as u64
            && fs::read(&path).map_err(|error| error.to_string())? == bytes
        {
            matches.push(path);
        }
    }
    Ok(matches)
}
