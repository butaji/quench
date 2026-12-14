//! Rustfmt-normalised sources. Every measure runs on the code as rustfmt lays it out, so joining
//! statements onto one line, or splitting one over several, cannot move a function's or a file's
//! length (rule R-m): only a real split does. `#[rustfmt::skip]` is dropped before formatting, so
//! an item cannot opt out of the layout it is measured in. Laid-out sources are cached under
//! `target/quench-lint-fmt`, keyed by a hash of the raw text and the rustfmt version, so a run
//! formats only the files that changed.

use std::{
    borrow::Cow,
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    process::{Command, Stdio},
    thread,
};

/// The one layout every measured source is put in: rustfmt's defaults for the workspace edition.
const RUSTFMT_ARGS: &[&str] = &["--edition", "2024", "--emit", "stdout", "--quiet"];
/// Attributes that would keep an item in its hand layout.
const SKIP_ATTRIBUTES: &[&str] = &["#![rustfmt::skip]", "#[rustfmt::skip]"];
/// Where laid-out sources are kept between runs.
const CACHE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/quench-lint-fmt");

pub struct Layout(String);

/// One file's syntax. Rustfmt may introduce tokens, so rules over original
/// text reuse the formatted tree only when the two spellings agree.
pub struct Source {
    raw: String,
    pub text: String,
    pub syntax: syn::File,
}

impl Source {
    pub fn original(&self) -> Option<Cow<'_, syn::File>> {
        if self.raw == self.text {
            Some(Cow::Borrowed(&self.syntax))
        } else {
            syn::parse_file(&self.raw).ok().map(Cow::Owned)
        }
    }
}

impl Layout {
    pub fn new() -> Result<Self, String> {
        let _ = std::fs::create_dir_all(CACHE);
        rustfmt_version().map(Self)
    }

    pub fn read(&self, path: &std::path::Path) -> Result<Source, String> {
        let file = path.display();
        let raw = std::fs::read_to_string(path).map_err(|error| format!("{file}: {error}"))?;
        let cached = format!("{CACHE}/{:016x}.rs", key(&self.0, &raw));
        let laid_out = match std::fs::read_to_string(&cached) {
            Ok(text) => text,
            Err(_) => {
                let text = layout(&unskipped(&raw))
                    .map_err(|error| format!("{file}: rustfmt: {error}"))?;
                let _ = std::fs::write(&cached, &text);
                text
            }
        };
        let syntax = syn::parse_file(&laid_out)
            .map_err(|error| format!("{file}:{}: {error}", error.span().start().line))?;
        Ok(Source {
            raw,
            text: laid_out,
            syntax,
        })
    }
}

/// The rustfmt version, part of every cache key: another rustfmt may lay code out differently.
fn rustfmt_version() -> Result<String, String> {
    let output = Command::new("rustfmt")
        .arg("--version")
        .output()
        .map_err(|error| format!("rustfmt: {error}"))?;
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}

/// The cache key of `raw` laid out by rustfmt `version`: `DefaultHasher::new` is unkeyed, so the
/// key is the same from run to run.
fn key(version: &str, raw: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    (version, raw).hash(&mut hasher);
    hasher.finish()
}

/// `source` without the attributes that exempt items from formatting.
fn unskipped(source: &str) -> String {
    SKIP_ATTRIBUTES
        .iter()
        .fold(source.to_owned(), |text, attribute| {
            text.replace(attribute, "")
        })
}

/// `source` as rustfmt prints it.
fn layout(source: &str) -> Result<String, String> {
    let mut child = Command::new("rustfmt")
        .args(RUSTFMT_ARGS)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let mut input = child.stdin.take().ok_or("no stdin")?;
    let text = source.to_owned();
    let writer = thread::spawn(move || input.write_all(text.as_bytes()));
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    writer
        .join()
        .map_err(|_| "stdin writer panicked".to_owned())?
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr)
            .lines()
            .next()
            .unwrap_or("failed")
            .to_owned());
    }
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}

#[test]
fn original_tokens_survive_layout_changes() {
    let text = "fn f() { call(a, b,); }";
    let mut source = Source {
        raw: text.into(),
        text: text.into(),
        syntax: syn::parse_file(text).unwrap(),
    };
    assert!(matches!(source.original(), Some(Cow::Borrowed(_))));
    source.raw = "fn f() { call(a, b); }".into();
    let original = source.original().unwrap();
    assert_ne!(
        crate::token_text::compact(&*original),
        crate::token_text::compact(&source.syntax)
    );
}
