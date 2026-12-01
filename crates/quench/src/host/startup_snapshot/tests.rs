use super::*;

#[test]
fn preloaded_builtins_are_public_builtins() {
    for name in PRELOADED_BUILTINS {
        assert!(
            crate::modules::module_shared_vm::BUILTIN_MODULES.contains(name),
            "{name}"
        );
    }
}

#[test]
fn automatic_restores_follow_entry_loading_and_platform_policy() {
    use entry_graph::EntryLoading;
    let file = SnapshotEntry::File(std::path::Path::new("/app/main.js"));
    let inline = SnapshotEntry::Inline("console.log(42)");
    for loading in [
        EntryLoading::SelfContained,
        EntryLoading::Console,
        EntryLoading::Modules,
    ] {
        assert!(restores(&inline, loading, None));
        assert_eq!(
            restores(&file, loading, None),
            BOOTSTRAP_SMALL_ENTRIES || loading == EntryLoading::Modules
        );
    }
}

#[test]
fn automatic_restores_follow_the_memory_policy() {
    use entry_graph::EntryLoading;
    use quench_runtime::MemoryPolicy;
    let file = SnapshotEntry::File(std::path::Path::new("/app/main.js"));
    let inline = SnapshotEntry::Inline("console.log(42)");
    assert!(restores(
        &file,
        EntryLoading::Modules,
        Some(MemoryPolicy::Throughput)
    ));
    assert!(!restores(
        &file,
        EntryLoading::Modules,
        Some(MemoryPolicy::MemoryFirst)
    ));
    assert!(!restores(
        &inline,
        EntryLoading::Console,
        Some(MemoryPolicy::MemoryFirst)
    ));
    assert_eq!(
        restores(&file, EntryLoading::Console, Some(MemoryPolicy::Throughput)),
        BOOTSTRAP_SMALL_ENTRIES
    );
}

#[test]
fn a_failed_build_keeps_its_lock_and_leaves_no_unfinished_write() {
    let directory =
        std::env::temp_dir().join(format!("quench-snapshot-build-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    // A file name naming no snapshot kind fails the build before it writes anything.
    let path = directory.join("0123456789abcdef.unknown.qss");
    let lock = path.with_extension(LOCK_EXTENSION);
    std::fs::write(&lock, b"").unwrap();
    assert!(build(&path).is_err());
    assert!(
        lock.exists(),
        "a failed build backs off by keeping its lock"
    );
    assert!(!path.exists());
    // A builder that died left an unfinished write; clearing its stale lock removes it,
    // and nothing else.
    let unfinished = unfinished_write(&path, 4242);
    let other = directory.join("0123456789abcdef.unknown.qss.notes");
    std::fs::write(&unfinished, b"partial").unwrap();
    std::fs::write(&other, b"").unwrap();
    remove_unfinished_writes(&path);
    assert!(!unfinished.exists());
    assert!(other.exists());
    std::fs::remove_dir_all(&directory).unwrap();
}
