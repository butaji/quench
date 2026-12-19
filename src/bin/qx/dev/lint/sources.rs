//! The repository's sources, read once for every check: each Rust file as syntax, and each `.qc`
//! file as its top-level forms in one shared `Blocks`, so that a datum compares across files.

use std::fs;
use std::path::{Path, PathBuf};

use ql::block::{Blocks, Ref};
use ql::qc::reader::read_all;

/// Directories the walk never enters: build output and version control.
const SKIPPED: &[&str] = &["target", ".git"];

/// A Rust file: its path from the repository root and its syntax.
pub struct RustFile {
    pub path: String,
    pub syntax: syn::File,
}

/// A QuenchCode file: its path from the root, its text and its top-level forms.
pub struct QcFile {
    pub path: String,
    pub text: String,
    pub forms: Vec<Ref>,
}

/// Every source of the repository.
pub struct Corpus {
    pub rust: Vec<RustFile>,
    pub qc: Vec<QcFile>,
    pub blocks: Blocks,
}

impl Corpus {
    pub fn load() -> Result<Self, String> {
        let root = ql::root();
        let mut paths = Vec::new();
        walk(root, &mut paths)?;
        paths.sort();
        let mut corpus = Corpus {
            rust: Vec::new(),
            qc: Vec::new(),
            blocks: Blocks::default(),
        };
        for path in &paths {
            corpus.add(root, path)?;
        }
        Ok(corpus)
    }

    fn add(&mut self, root: &Path, path: &Path) -> Result<(), String> {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .display()
            .to_string();
        let kind = path.extension().and_then(|ext| ext.to_str());
        if !matches!(kind, Some("rs" | "qc")) {
            return Ok(());
        }
        let text = fs::read_to_string(path).map_err(|e| format!("{rel}: {e}"))?;
        match kind {
            Some("rs") => {
                let syntax = syn::parse_file(&text).map_err(|e| format!("{rel}: {e}"))?;
                self.rust.push(RustFile { path: rel, syntax });
            }
            Some("qc") => {
                let list = read_all(&mut self.blocks, text.as_bytes())
                    .map_err(|e| format!("{rel}: {e}"))?;
                let forms = self.blocks.items(list.payload()).to_vec();
                self.qc.push(QcFile {
                    path: rel,
                    text,
                    forms,
                });
            }
            _ => {}
        }
        Ok(())
    }
}

/// Collects the Rust and QuenchCode files under `dir`.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        let skipped = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| SKIPPED.contains(&name));
        if path.is_dir() {
            if !skipped {
                walk(&path, out)?;
            }
        } else {
            out.push(path);
        }
    }
    Ok(())
}
