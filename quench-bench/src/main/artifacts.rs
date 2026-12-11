use crate::*;

pub(crate) fn artifact(path: &Path) -> Artifact {
    let metadata = fs::metadata(path).ok();
    let modified_unix_ns = metadata
        .as_ref()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos());
    Artifact {
        path: path.display().to_string(),
        size_bytes: metadata.map(|metadata| metadata.len()),
        modified_unix_ns,
        sha256: sha256(path),
    }
}

pub(crate) fn fixture_artifact(suite: Suite, file: &Path) -> Artifact {
    if suite != Suite::JetStream3 {
        return artifact(file);
    }
    let mut source = artifact(&jetstream::source_path(file));
    source.path = file.display().to_string();
    source
}

/// Hex digits of a SHA-256 digest.
pub(crate) const SHA256_HEX_LEN: usize = 64;

pub(crate) fn valid_sha256(hash: &str) -> bool {
    hash.len() == SHA256_HEX_LEN && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(crate) fn sha256(path: &Path) -> Option<String> {
    if fs::metadata(path).ok()?.is_dir() {
        static JETSTREAM_ROOT_HASH: OnceLock<Option<String>> = OnceLock::new();
        if fs::canonicalize(path).ok().is_some_and(|path| {
            fs::canonicalize(jetstream::SUITE_DIR).is_ok_and(|root| path == root)
        }) {
            return JETSTREAM_ROOT_HASH
                .get_or_init(|| sha256_directory(path))
                .clone();
        }
        return sha256_directory(path);
    }
    sha256_file(path)
}

pub(crate) fn sha256_file(path: &Path) -> Option<String> {
    let output = Command::new("shasum")
        .args(["-a", "256"])
        .arg(path)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .or_else(|| {
            Command::new("sha256sum")
                .arg(path)
                .output()
                .ok()
                .filter(|output| output.status.success())
        })?;
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .next()
        .map(str::to_string)
}

pub(crate) fn sha256_directory(root: &Path) -> Option<String> {
    let mut entries = directory_entries(root)?;
    entries.sort_by_key(|left| relative_name(root, left));
    let mut child = spawn_sha256()?;
    let mut input = child.stdin.take()?;
    for path in entries {
        write_entry(&mut input, root, &path)?;
    }
    drop(input);
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .next()
        .map(str::to_string)
}

/// Every path under `root` except `.git` entries, parents before their children.
fn directory_entries(root: &Path) -> Option<Vec<PathBuf>> {
    fn collect(directory: &Path, entries: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry.file_name() == ".git" {
                continue;
            }
            let path = entry.path();
            let file_type = entry.file_type()?;
            entries.push(path.clone());
            if file_type.is_dir() {
                collect(&path, entries)?;
            }
        }
        Ok(())
    }

    let mut entries = Vec::new();
    collect(root, &mut entries).ok()?;
    Some(entries)
}

fn relative_name(root: &Path, path: &Path) -> Option<Vec<u8>> {
    let relative = path.strip_prefix(root).ok()?;
    let normalized = relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    Some(normalized.into_bytes())
}

fn spawn_sha256() -> Option<std::process::Child> {
    Command::new("sha256sum")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .or_else(|_| {
            Command::new("shasum")
                .args(["-a", "256"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
        })
        .ok()
}

/// Writes one entry of the directory digest stream: a tagged, length-prefixed record.
fn write_entry(input: &mut impl std::io::Write, root: &Path, path: &Path) -> Option<()> {
    let name = relative_name(root, path)?;
    let metadata = fs::symlink_metadata(path).ok()?;
    let file_type = metadata.file_type();
    let name_len = u64::try_from(name.len()).ok()?;
    if file_type.is_symlink() {
        let target = fs::read_link(path).ok()?.to_string_lossy().into_owned();
        let target = target.as_bytes();
        input.write_all(b"L").ok()?;
        input.write_all(&name_len.to_be_bytes()).ok()?;
        input.write_all(&name).ok()?;
        input
            .write_all(&u64::try_from(target.len()).ok()?.to_be_bytes())
            .ok()?;
        input.write_all(target).ok()?;
    } else if file_type.is_dir() {
        input.write_all(b"D").ok()?;
        input.write_all(&name_len.to_be_bytes()).ok()?;
        input.write_all(&name).ok()?;
    } else if file_type.is_file() {
        input.write_all(b"F").ok()?;
        input.write_all(&name_len.to_be_bytes()).ok()?;
        input.write_all(&name).ok()?;
        input.write_all(&metadata.len().to_be_bytes()).ok()?;
        let mut file = fs::File::open(path).ok()?;
        std::io::copy(&mut file, input).ok()?;
    } else {
        return None;
    }
    Some(())
}
