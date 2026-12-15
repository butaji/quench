//! Deterministic file discovery: the files of a tree by extension, in sorted path order.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// The files under `root` whose extension is one of `extensions`, sorted by path. A file whose name
/// ends with `skip_suffix` is left out, and subdirectories are entered only when `recursive` is set.
/// Symbolic links are not followed.
pub fn files(
    root: &Path,
    extensions: &[&str],
    skip_suffix: Option<&str>,
    recursive: bool,
) -> io::Result<Vec<PathBuf>> {
    let wanted = |path: &Path| {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extensions.contains(&extension))
            && !skip_suffix.is_some_and(|suffix| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(suffix))
            })
    };
    let mut found = Vec::new();
    collect(root, recursive, &wanted, &mut found)?;
    found.sort();
    Ok(found)
}

fn collect(
    directory: &Path,
    recursive: bool,
    wanted: &impl Fn(&Path) -> bool,
    found: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if recursive {
                collect(&path, recursive, wanted, found)?;
            }
        } else if wanted(&path) {
            found.push(path);
        }
    }
    Ok(())
}
