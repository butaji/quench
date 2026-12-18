//! Source inputs of objects compiled directly by rustc from a Cargo build script.
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

/// The first rule lists every input, escaping spaces as `\ `. Generated files
/// are outputs of this build and must never trigger another build.
pub fn sources(manifest: &Path, out: &Path, text: &str) -> Option<BTreeSet<PathBuf>> {
    let (_, inputs) = text.lines().next()?.split_once(": ")?;
    let escaped;
    let inputs = if inputs.contains("\\ ") {
        escaped = inputs.replace("\\ ", "\0");
        &escaped
    } else {
        inputs
    };
    let files: BTreeSet<_> = inputs
        .split_whitespace()
        .map(|path| {
            if path.contains('\0') {
                manifest.join(path.replace('\0', " "))
            } else {
                manifest.join(path)
            }
        })
        .filter(|path| !path.starts_with(out))
        .collect();
    (!files.is_empty()).then_some(files)
}

#[test]
fn only_sources_of_the_first_rule_are_watched() {
    let manifest = Path::new("host");
    let out = manifest.join("out");
    let parse = |rule| sources(manifest, &out, rule);
    let deps = "obj: a.rs out/generated.rs path\\ with\\ spaces.rs a.rs\nother: b.rs";
    assert_eq!(
        parse(deps),
        Some(BTreeSet::from([
            manifest.join("a.rs"),
            manifest.join("path with spaces.rs")
        ]))
    );
    assert_eq!(parse("obj: out/generated.rs"), None);
    assert_eq!(parse("invalid"), None);
}

#[test]
fn source_paths_with_nul_keep_legacy_space_decoding() {
    let manifest = Path::new("root");
    let out = manifest.join("out");
    assert_eq!(
        sources(manifest, &out, "obj: first\0second.rs"),
        Some(BTreeSet::from([manifest.join("first second.rs")]))
    );
}
