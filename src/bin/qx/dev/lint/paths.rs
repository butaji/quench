//! Path copies: a repository path literal, `qc/....qc` or `tests/...`, written in more than one
//! place. Each path has one owner const, and every other use refers to it. Rust literals are
//! read from the token stream, so a path inside a macro counts; QuenchCode strings from the forms.

use proc_macro2::{TokenStream, TokenTree};
use ql::block::{Atom, Blocks, Ref};
use quote::ToTokens;

use super::sources::Corpus;
use super::{Findings, Rule, Site, line_containing};

/// The prefix of a test fixture path and of a `.qc` source path's directory.
const TEST_PREFIX: &str = "tests/";
const QC_PREFIX: &str = "qc/";
const QC_SUFFIX: &str = ".qc";

pub fn scan(corpus: &Corpus, found: &mut Findings) {
    for file in &corpus.rust {
        let mut literals = Vec::new();
        rust_literals(file.syntax.to_token_stream(), &mut literals);
        for (path, line) in literals {
            let site = Site {
                file: file.path.clone(),
                line,
                name: path.clone(),
            };
            found.record(Rule::Path, path, site);
        }
    }
    for file in &corpus.qc {
        let mut paths = Vec::new();
        for &form in &file.forms {
            qc_strings(&corpus.blocks, form, &mut paths);
        }
        for path in paths.into_iter().filter(|path| is_path(path)) {
            let line = line_containing(&file.text, &format!("\"{path}\"")).unwrap_or(1);
            let site = Site {
                file: file.path.clone(),
                line,
                name: path.clone(),
            };
            found.record(Rule::Path, path, site);
        }
    }
}

/// Whether `text` is a repository path this check owns.
fn is_path(text: &str) -> bool {
    text.starts_with(TEST_PREFIX) || (text.starts_with(QC_PREFIX) && text.ends_with(QC_SUFFIX))
}

/// The path literals of `tokens` with their lines, groups read in place.
fn rust_literals(tokens: TokenStream, out: &mut Vec<(String, usize)>) {
    for tree in tokens {
        match tree {
            TokenTree::Group(group) => rust_literals(group.stream(), out),
            TokenTree::Literal(lit) => {
                let text = lit.to_string();
                let plain = text
                    .strip_prefix('"')
                    .and_then(|inner| inner.strip_suffix('"'));
                if let Some(path) = plain.filter(|path| is_path(path)) {
                    out.push((path.to_owned(), lit.span().start().line));
                }
            }
            TokenTree::Ident(_) | TokenTree::Punct(_) => {}
        }
    }
}

/// The string atoms under `r`, as text.
fn qc_strings(blocks: &Blocks, r: Ref, out: &mut Vec<String>) {
    match blocks.atom(r) {
        Atom::Node(n) => {
            for &item in blocks.items(n) {
                qc_strings(blocks, item, out);
            }
        }
        Atom::Str(bytes) => out.push(String::from_utf8_lossy(bytes).into_owned()),
        _ => {}
    }
}
