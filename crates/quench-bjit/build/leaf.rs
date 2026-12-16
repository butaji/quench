//! Only closed stencil modules can omit their contents from dependency
//! discovery. Every shard still binds its own normalized source.
use crate::fnv::{FNV128_OFFSET_BASIS, fnv128_bytes};
use proc_macro2::{TokenStream, TokenTree};
use rustc_hash::FxHashSet;
use std::{fs, path::Path};

const RECORD: &str = "stencil-leaves";
const RULE: u128 = fnv128_bytes(FNV128_OFFSET_BASIS, include_bytes!("leaf.rs"));

/// Only the numeric dispatcher gives a leaf a trusted macro in lexical scope.
#[derive(Clone, Copy)]
enum Scope {
    Plain,
    Numeric,
}

impl Scope {
    fn of(root: &Path, path: &Path) -> Option<Self> {
        let local = path.strip_prefix(root).ok()?;
        if local.extension()? != "rs"
            || !local
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return None;
        }
        Some(if crate::Family::numeric_leaf(path) {
            Self::Numeric
        } else {
            Self::Plain
        })
    }
}

/// Each record proves one outcome for one source digest under this checker.
/// Keep only this build's inputs. Truncation costs at most a recheck.
#[derive(Default)]
pub(super) struct Proofs {
    previous: FxHashSet<u128>,
    current: Vec<u8>,
}

impl Proofs {
    pub(super) fn load(out: &Path) -> Self {
        let bytes = fs::read(out.join(RECORD)).unwrap_or_default();
        let (records, _) = bytes.as_chunks();
        let previous = records.iter().copied().map(u128::from_le_bytes).collect();
        Self {
            previous,
            current: Vec::with_capacity(bytes.len()),
        }
    }

    pub(super) fn save(&self, out: &Path) {
        let _ = crate::build_write::write_if_changed(&out.join(RECORD), &self.current);
    }

    pub(super) fn certified(
        &mut self,
        root: &Path,
        path: &Path,
        bytes: &[u8],
        digest: u128,
    ) -> bool {
        let Some(scope) = Scope::of(root, path) else {
            return false;
        };
        let key = fnv128_bytes(RULE ^ digest, &[scope as u8]);
        let closed = self.previous.contains(&key)
            || (!self.previous.contains(&!key) && closed(bytes, scope));
        let record = if closed { key } else { !key };
        self.current.extend_from_slice(&record.to_le_bytes());
        closed
    }
}

fn closed(bytes: &[u8], scope: Scope) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    // These common open forms can only veto reuse. The token check remains
    // authoritative for other spellings and nested syntax.
    if ["#[derive", "#[path", "#[cfg", "macro_rules!"]
        .iter()
        .any(|s| text.contains(s))
    {
        return false;
    }
    text.parse().ok().is_some_and(|tokens| local(tokens, scope))
}

/// Reject modules, macro definitions and arbitrary expansion, even inside
/// expressions. The lexically enclosing dispatch_static! only expands its
/// arguments into const tests. Check its arguments recursively as well.
fn local(stream: TokenStream, scope: Scope) -> bool {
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
            TokenTree::Group(group) if !local(group.stream(), scope) => return false,
            _ => {}
        }
        dispatch = matches!((scope, qualified, &token), (Scope::Numeric, false, TokenTree::Ident(id)) if id == "dispatch_static");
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
        Some(TokenTree::Ident(id)) if id == "cold" || id == "inline" => {
            local(tokens.collect(), Scope::Plain)
        }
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
        assert!(!closed(source.as_bytes(), Scope::Numeric), "{source}");
    }
    assert!(closed(
        b"//! local\n#[inline(always)] fn f() { if D != X {} }",
        Scope::Plain
    ));
}

#[test]
fn proofs_bind_the_source_and_lexical_scope() {
    let out = std::env::temp_dir().join(format!("quench-proofs-{}", std::process::id()));
    fs::create_dir_all(&out).unwrap();
    let root = Path::new("stencils");
    let math = root.join("numeric/math.rs");
    let other = root.join("other.rs");
    let body = b"fn f() { dispatch_static! { K, _ => a(), } }";
    let hash = fnv128_bytes(FNV128_OFFSET_BASIS, body);
    let mut proofs = Proofs::default();
    assert!(proofs.certified(root, &math, body, hash));
    proofs.save(&out);
    let mut loaded = Proofs::load(&out);
    assert!(!loaded.certified(root, &other, body, hash));
    assert!(loaded.certified(root, &math, body, hash));
    let edge = b"mod child;";
    assert!(!loaded.certified(root, &math, edge, fnv128_bytes(FNV128_OFFSET_BASIS, edge)));
    assert!(Scope::of(root, &root.join("../other.rs")).is_none());
    assert!(Scope::of(root, &root.join("input.txt")).is_none());
    fs::write(out.join(RECORD), b"torn").unwrap();
    assert!(Proofs::load(&out).previous.is_empty());
    fs::remove_file(out.join(RECORD)).unwrap();
    fs::remove_dir(out).unwrap();
}
