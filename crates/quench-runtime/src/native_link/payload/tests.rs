use super::*;

#[test]
fn runtime_payload_verification_rejects_changed_code() {
    let before = fs::read(std::env::current_exe().unwrap()).unwrap();
    let file = object::File::parse(before.as_slice()).unwrap();
    let (offset, size) = file
        .sections()
        .find(|section| section.kind() == object::SectionKind::Text && section.size() != 0)
        .unwrap()
        .file_range()
        .unwrap();
    assert_ne!(size, 0);
    let mut changed = before.clone();
    changed[usize::try_from(offset).unwrap()] ^= 1;
    let error = verify_runtime_payload(&before, &changed).err().unwrap();
    assert!(
        error.contains("runtime code, data or loader records"),
        "{error}"
    );
}

#[test]
fn runtime_payload_verification_rejects_changed_loader_records() {
    let before = fs::read(std::env::current_exe().unwrap()).unwrap();
    let file = object::File::parse(before.as_slice()).unwrap();
    let payload = loader_payload(&file).unwrap();
    let data = payload
        .iter()
        .find(|(_, bytes)| !bytes.is_empty())
        .map(|(_, bytes)| *bytes)
        .or_else(|| {
            file.sections()
                .find(|section| section.name_bytes().is_ok_and(|name| name == b".dynamic"))
                .and_then(|section| section.data().ok())
        });
    let Some(data) = data else {
        assert!(
            file.imports().unwrap().next().is_none(),
            "a dynamically linked fixture must have loader records"
        );
        return;
    };
    let offset = data.as_ptr() as usize - before.as_ptr() as usize;
    let mut changed = before.clone();
    changed[offset] ^= 1;
    let error = verify_runtime_payload(&before, &changed).err().unwrap();
    assert!(
        error.contains("runtime code, data or loader records"),
        "{error}"
    );
}

/// Compiles the fixture with its symbols and debug info, returning the executable.
fn compile_fixture(directory: &Path) -> std::path::PathBuf {
    let source = directory.join("program.rs");
    fs::write(&source, r#"fn main() { println!("payload: {:?}", std::env::args().skip(1).collect::<Vec<_>>()); }"#).unwrap();
    let original = directory.join("original");
    let compiled = Command::new("rustc")
        .arg(&source)
        .args(["-C", "strip=none", "-C", "debuginfo=1", "-o"])
        .arg(&original)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    original
}

/// The stripped program runs exactly as the unstripped one does: status, stdout and stderr.
fn assert_same_execution(original: &Path, stripped: &Path) {
    let oracle = Command::new(original)
        .args(["λ", "with spaces"])
        .output()
        .unwrap();
    let actual = Command::new(stripped)
        .args(["λ", "with spaces"])
        .output()
        .unwrap();
    assert!(
        actual.status.success(),
        "{}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(actual.status, oracle.status);
    assert_eq!(actual.stdout, oracle.stdout);
    assert_eq!(actual.stderr, oracle.stderr);
}

#[test]
fn stripping_preserves_runtime_payload_and_execution() {
    let directory =
        std::env::temp_dir().join(format!("quench symbol removal, {}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let original = compile_fixture(&directory);
    let stripped = directory.join("program");
    fs::copy(&original, &stripped).unwrap();
    let reduction = remove_offline_symbols(&stripped).unwrap();
    assert!(reduction.binary_bytes < reduction.unstripped_bytes);
    assert!(reduction.symbols_after < reduction.symbols_before);
    assert!(reduction.preserved_runtime_sections > 0);
    assert_same_execution(&original, &stripped);
    fs::remove_dir_all(directory).unwrap();
}
