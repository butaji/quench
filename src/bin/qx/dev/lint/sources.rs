//! The repository's sources, read once for every check: each Rust file as syntax, and each `.qc`
//! file as its top-level forms in one shared `Blocks`, so that a datum compares across files.

use std::fs;
use std::path::{Path, PathBuf};

use ql::block::{Blocks, Ref};
use ql::qc::reader::read_all;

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
        let paths = tracked(root)?;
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

/// The repository's sources are the files git tracks: worktrees, build output and scratch files
/// are not sources.
fn tracked(root: &Path) -> Result<Vec<PathBuf>, String> {
    let out = std::process::Command::new("git")
        .args(["ls-files", "-z", "--", "*.rs", "*.qc"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("git ls-files: {e}"))?;
    if !out.status.success() {
        return Err(format!("git ls-files: {}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(out.stdout.split(|&b| b == 0).filter(|p| !p.is_empty()).map(|p| root.join(String::from_utf8_lossy(p).as_ref())).collect())
}
