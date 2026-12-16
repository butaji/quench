//! A numeric module with no outgoing file edges contributes only its path
//! to discovery. The shard continues to bind every source token.
use proc_macro2::{TokenStream, TokenTree};
use std::{fs, path::Path};

/// A successful proof depends only on the checker's rules and the exact
/// bytes. A missing or torn record costs a recheck, never a cache hit.
pub(super) fn certified(path: &Path, bytes: &[u8], digest: u128) -> bool {
    let Some(out) = std::env::var_os("OUT_DIR") else {
        return closed(bytes);
    };
    let record = Path::new(&out)
        .join(path.file_name().unwrap())
        .with_extension("closed");
    const RULE: u128 =
        crate::fnv::fnv128_bytes(crate::fnv::FNV128_OFFSET_BASIS, include_bytes!("leaf.rs"));
    let key = (RULE ^ digest).to_le_bytes();
    if fs::read(&record).is_ok_and(|saved| saved == key) {
        return true;
    }
    if !closed(bytes) {
        return false;
    }
    let _ = fs::write(record, key);
    true
}

fn closed(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.parse().ok())
        .is_some_and(local)
}

/// Reject modules, macro definitions and arbitrary expansion, even inside
/// expressions. The lexically enclosing dispatch_static! only expands its
/// arguments into const tests. Check its arguments recursively as well.
fn local(stream: TokenStream) -> bool {
    let mut tokens = stream.into_iter().peekable();
    let mut qualified = false;
    let mut dispatch = false;
    while let Some(token) = tokens.next() {
        match &token {
            TokenTree::Ident(id) if id == "mod" || id == "macro" => return false,
            TokenTree::Punct(p) if p.as_char() == '#' => {
                tokens.next_if(|t| punct(t, '!'));
                let Some(TokenTree::Group(attr)) = tokens.next() else {
                    return false;
                };
                if !inert(attr.stream()) {
                    return false;
                }
            }
            TokenTree::Punct(p) if p.as_char() == '!' && !dispatch => {
                if !tokens.peek().is_some_and(|t| punct(t, '=')) {
                    return false;
                }
            }
            TokenTree::Group(group) if !local(group.stream()) => return false,
            _ => {}
        }
        dispatch =
            matches!((qualified, &token), (false, TokenTree::Ident(id)) if id == "dispatch_static");
        qualified = punct(&token, ':');
    }
    true
}

fn punct(token: &TokenTree, ch: char) -> bool {
    matches!(token, TokenTree::Punct(p) if p.as_char() == ch)
}

fn inert(stream: TokenStream) -> bool {
    let mut tokens = stream.into_iter();
    match tokens.next() {
        Some(TokenTree::Ident(id)) if id == "doc" => {
            tokens.next().is_some_and(|t| punct(&t, '='))
                && matches!(tokens.next(), Some(TokenTree::Literal(_)))
                && tokens.next().is_none()
        }
        Some(TokenTree::Ident(id)) if id == "cold" || id == "inline" => local(tokens.collect()),
        _ => false,
    }
}

#[test]
fn expansion_and_external_modules_require_discovery() {
    for source in [
        "mod child;",
        "fn f() { #[path = \"other.rs\"] mod child; }",
        "fn f() { include!(\"other.rs\"); }",
        "fn f() { dispatch_static! { K, _ => include_bytes!(\"x\"), } }",
        "fn f() { other::dispatch_static!(); }",
        "#[doc = include_str!(\"x\")] fn f() {}",
        "#[derive(Custom)] struct S;",
        "macro_rules! make { () => {} }",
        "fn broken(",
    ] {
        assert!(!closed(source.as_bytes()), "{source}");
    }
    assert!(closed(
        b"//! local\n#[inline(always)] fn f() { if D != X {} }"
    ));
}
