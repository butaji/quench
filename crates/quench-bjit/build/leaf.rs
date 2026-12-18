//! Closed modules and independent items can omit their contents from dependency
//! discovery. Every shard still binds its own normalized source.
use crate::fnv::{FNV128_OFFSET_BASIS, fnv128_bytes};
use proc_macro2::{TokenStream, TokenTree};
use rustc_hash::FxHashMap;
use std::{fs, path::Path};

const RECORD: &str = "stencil-leaves";
const RULE: u128 = fnv128_bytes(FNV128_OFFSET_BASIS, include_bytes!("leaf.rs"));

/// Only the numeric dispatcher gives a leaf a trusted macro in lexical scope.
#[derive(Clone, Copy)]
enum Scope {
    Plain,
    Numeric,
    /// Only whole closed modules qualify in the shared interpreter tree.
    Staged,
}

impl Scope {
    fn of(root: &Path, path: &Path) -> Option<Self> {
        use crate::selection::{ROW_BINDINGS, STAGED};
        let local = path.strip_prefix(root).ok()?;
        let (file, scope) = match local.strip_prefix(STAGED) {
            Ok(file) if file.starts_with(ROW_BINDINGS) => (file, Self::Plain),
            Ok(file) => (file, Self::Staged),
            Err(_) if super::super::Family::numeric_leaf(path) => (local, Self::Numeric),
            Err(_) => (local, Self::Plain),
        };
        let normal = file
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)));
        (normal && file.extension()? == "rs").then_some(scope)
    }
}

/// Each record proves one projection for an exact input under its rule.
/// Keep only this build's inputs. Truncation costs at most a recheck.
#[derive(Default)]
pub(super) struct Proofs {
    previous: FxHashMap<u128, u128>,
    current: Vec<u8>,
}

impl Proofs {
    pub(super) fn load(out: &Path) -> Self {
        let bytes = fs::read(out.join(RECORD)).unwrap_or_default();
        let (words, _) = bytes.as_chunks::<{ size_of::<u128>() }>();
        let (records, _) = words.as_chunks::<2>();
        let previous = records
            .iter()
            .map(|&[key, value]| (u128::from_le_bytes(key), u128::from_le_bytes(value)))
            .collect();
        Self {
            previous,
            current: Vec::with_capacity(bytes.len()),
        }
    }

    pub(super) fn save(&self, out: &Path) {
        let _ = crate::build_write::write_if_changed(&out.join(RECORD), &self.current);
    }

    pub(super) fn lookup(&self, key: u128) -> Option<u128> {
        self.previous.get(&key).copied()
    }

    pub(super) fn record(&mut self, key: u128, value: u128) {
        self.current.extend_from_slice(&key.to_le_bytes());
        self.current.extend_from_slice(&value.to_le_bytes());
    }

    pub(super) fn dependency(
        &mut self,
        root: &Path,
        path: &Path,
        bytes: &[u8],
        digest: u128,
    ) -> u128 {
        let Some(scope) = Scope::of(root, path) else {
            return digest;
        };
        let key = fnv128_bytes(RULE ^ digest, &[scope as u8]);
        let value = self.lookup(key).unwrap_or_else(|| {
            if closed(bytes, scope) {
                0
            } else if matches!(scope, Scope::Staged) {
                // Parsing every open interpreter module costs more than discovery.
                digest
            } else {
                residual(bytes).unwrap_or(digest)
            }
        });
        self.record(key, value);
        value
    }
}

/// A module owner may mix dependency declarations with local computations.
/// Keep the original tokens of every open item, including imports, attributes,
/// macro definitions and invocations. Only erase proven local functions and
/// constants. A parse failure always binds the complete source.
fn residual(bytes: &[u8]) -> Option<u128> {
    use syn::parse::Parser;
    let text = std::str::from_utf8(bytes).ok()?;
    // Mixed modules can also hold staged rows with a conditional inline policy.
    if !(text.contains("mod ") && text.contains("#[inline") || text.contains("#[cfg_attr")) {
        return None;
    }
    project.parse_str(text).ok()
}

fn project(input: syn::parse::ParseStream<'_>) -> syn::Result<u128> {
    let mut hash = crate::fnv::Fnv128(RULE);
    let start = input.cursor();
    input.call(syn::Attribute::parse_inner)?;
    hash.field(between(start, input.cursor()).to_string().as_bytes());
    while !input.is_empty() {
        let start = input.cursor();
        let candidate = computation(input)?;
        let tokens = between(start, input.cursor());
        if candidate && local(tokens.clone(), Scope::Plain) {
            continue;
        }
        hash.field(tokens.to_string().as_bytes());
    }
    Ok(hash.0)
}

/// Only the item's boundary matters. Keep every token for the dependency
/// check, but avoid building a statement tree for a function body.
fn computation(input: syn::parse::ParseStream<'_>) -> syn::Result<bool> {
    use syn::parse::discouraged::Speculative;
    let head = input.fork();
    head.call(syn::Attribute::parse_outer)?;
    head.parse::<syn::Visibility>()?;
    if head.parse::<syn::Signature>().is_ok() && head.peek(syn::token::Brace) {
        head.parse::<proc_macro2::Group>()?;
        input.advance_to(&head);
        return Ok(true);
    }
    Ok(matches!(input.parse::<syn::Item>()?, syn::Item::Const(_)))
}

fn between<'a>(mut start: syn::buffer::Cursor<'a>, end: syn::buffer::Cursor<'a>) -> TokenStream {
    let mut tokens = TokenStream::new();
    while start != end {
        let (token, next) = start.token_tree().unwrap();
        tokens.extend([token]);
        start = next;
    }
    tokens
}

fn closed(bytes: &[u8], scope: Scope) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    if matches!(scope, Scope::Staged)
        && let Some(closed) = staged_closure(text)
    {
        return closed;
    }
    if ["#[derive", "#[path", "#[cfg(", "macro_rules!"]
        .iter()
        .any(|s| text.contains(s))
    {
        return false;
    }
    text.parse().ok().is_some_and(|tokens| local(tokens, scope))
}

/// A staged file with no module or macro syntax and only literal inline
/// hints cannot introduce a source dependency. Unknown spellings still
/// take the token path. This proves dependency closure, not Rust syntax.
fn staged_closure(text: &str) -> Option<bool> {
    if text.contains("mod ")
        || text.match_indices('!').any(|(at, _)| {
            !text[..at].ends_with("//")
                && !text[at..].starts_with("!=")
                && !matches!(text.as_bytes().get(at + 1), Some(byte) if byte.is_ascii_alphanumeric() || *byte == b'_')
        })
    {
        return Some(false);
    }
    if text.contains("mod") || text.contains("macro") {
        return None;
    }
    text.match_indices('#')
        .all(|(at, _)| {
            text[at..].starts_with("#[cfg_attr(not(quench_unoptimized), inline(always))]")
                || text[at..].starts_with("#[inline]")
        })
        .then_some(true)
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
        Some(TokenTree::Ident(id)) if id == "cfg_attr" => conditional_inline(tokens),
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

/// A conditional inline hint cannot add inputs. Keep every other conditional
/// attribute open, including additional attributes after the hint.
fn conditional_inline(mut tokens: impl Iterator<Item = TokenTree>) -> bool {
    let (Some(TokenTree::Group(group)), None) = (tokens.next(), tokens.next()) else {
        return false;
    };
    // Nested commas belong to their own group. Only one hint may follow
    // the predicate, and its arguments still undergo the local token check.
    let args = group.stream();
    let mut terms = args.clone().into_iter().peekable();
    if !terms.any(|t| punct(&t, ','))
        || !matches!(terms.next(), Some(TokenTree::Ident(id)) if id == "inline")
    {
        return false;
    }
    terms.next_if(|t| matches!(t, TokenTree::Group(_)));
    terms.next_if(|t| punct(t, ','));
    terms.next().is_none() && local(args, Scope::Plain)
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
        "#[cfg_attr(test, custom)] fn f() {}",
        "#[cfg_attr(test, inline, custom)] fn f() {}",
        "#[cfg_attr(any(a, b), inline(always), custom)] fn f() {}",
        "#[cfg_attr(any(a, include!()), inline)] fn f() {}",
        "#[cfg_attr(test, inline(include_str!(\"x\")))] fn f() {}",
        "macro_rules! make { () => {} }",
        "fn broken(",
    ] {
        assert!(!closed(source.as_bytes(), Scope::Numeric), "{source}");
    }
    assert!(closed(
        b"#[cfg_attr(any(a, b), inline(always),)] fn f() {}",
        Scope::Plain
    ));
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
    assert_eq!(proofs.dependency(root, &math, body, hash), 0);
    proofs.save(&out);
    let mut loaded = Proofs::load(&out);
    assert_eq!(loaded.dependency(root, &other, body, hash), hash);
    assert_eq!(loaded.dependency(root, &math, body, hash), 0);
    let edge = b"mod child;";
    assert_ne!(
        loaded.dependency(root, &math, edge, fnv128_bytes(FNV128_OFFSET_BASIS, edge)),
        0
    );
    let staged = root.join("../../quench-runtime/src/staged/stencil_rows/values.rs");
    let inline = b"#[cfg_attr(not(quench_unoptimized), inline(always))] fn f() {}";
    let proof = |bytes: &[u8]| fnv128_bytes(FNV128_OFFSET_BASIS, bytes);
    assert_eq!(loaded.dependency(root, &staged, inline, proof(inline)), 0);
    assert_ne!(loaded.dependency(root, &staged, edge, proof(edge)), 0);
    assert!(Scope::of(root, &root.join("../other.rs")).is_none());
    assert!(Scope::of(root, &root.join("input.txt")).is_none());
    fs::write(out.join(RECORD), b"torn").unwrap();
    assert!(Proofs::load(&out).previous.is_empty());
    fs::remove_file(out.join(RECORD)).unwrap();
    fs::remove_dir(out).unwrap();
}

#[test]
fn discovery_residual_binds_open_items_only() {
    let shape = |body: &str| {
        let source = format!("mod child; #[inline(always)] fn f() {{ {body} }}");
        residual(source.as_bytes()).unwrap()
    };
    let initial = shape("let _ = 1;");
    assert_eq!(initial, shape("let _ = 2;"));
    assert_eq!(initial, shape("} const C: u8 = 3; fn g() {"));
    for body in [
        "mod nested;",
        "include!(\"x.rs\");",
        "#[cfg(test)] mod more;",
        "} use x::y; fn g() {",
        "} macro_rules! define { () => {} } fn g() {",
        "} #[custom] fn g() {",
    ] {
        assert_ne!(initial, shape(body), "{body}");
    }
    assert_ne!(shape("include!(\"x.rs\");"), shape("include!(\"y.rs\");"));
    assert!(residual(b"mod child; #[inline] fn f(").is_none());
}

#[test]
fn signature_projection_preserves_nested_and_adjacent_dependencies() {
    let project = |body: &str, child: &str| {
        let source = format!(
            "mod before; #[inline] pub(crate) unsafe fn f<T>() where T: Copy {{ {body} }} mod {child};"
        );
        residual(source.as_bytes()).unwrap()
    };
    let base = project("let _ = 1;", "after");
    assert_eq!(base, project("if true { return; }", "after"));
    assert_ne!(base, project("let _ = 1;", "another"));
    assert_ne!(base, project("if true { mod nested; }", "after"));
    assert_ne!(
        project(r#"if true { include!("a"); }"#, "after"),
        project(r#"if true { include!("b"); }"#, "after"),
    );
}

#[test]
fn staged_shortcut_accepts_only_literal_hints() {
    let hint = "#[cfg_attr(not(quench_unoptimized), inline(always))]";
    let source = format!("//! row\n{hint} fn f() {{ if A != B {{ return; }} }}");
    assert_eq!(staged_closure(&source), Some(true));
    assert!(local(source.parse().unwrap(), Scope::Staged));
    for item in [
        "mod/**/child;",
        "mod\nchild;",
        "macro expand() {}",
        "#[inline] #[custom] fn g() {}",
        "#[cfg_attr(test, inline, custom)] fn g() {}",
        r#"fn g() { include /* comment */ !("data"); }"#,
        r#"fn g() { env!("VALUE"); }"#,
    ] {
        let mixed = format!("{source} {item}");
        assert_ne!(staged_closure(&mixed), Some(true), "{item}");
        assert!(!closed(mixed.as_bytes(), Scope::Staged), "{item}");
    }
}

#[test]
fn staged_shortcut_accepts_prefix_bang_and_rejects_macro_groups() {
    for source in [
        "fn f(flag: bool) { if !flag {} }",
        "fn f() { let flag = true; let _ = !flag; }",
        "fn f() { let _ = !_flag; }",
        "const MASK: u32 = !1;",
    ] {
        assert_eq!(staged_closure(source), Some(true), "{source}");
    }
    for source in [
        "fn f() { call!(); }",
        "fn f() { call ! (); }",
        "fn f() { call! /* comment */ (); }",
        "fn f() { call!{}; }",
        "fn f() { call![]; }",
        "fn f() { let _ = ! flag; }",
        "fn f() { let _ = !(flag); }",
        "fn f() { let _ = !/* comment */flag; }",
    ] {
        assert_eq!(staged_closure(source), Some(false), "{source}");
    }
    assert_eq!(staged_closure("macro_rules!name { () => {} }"), None);
    assert_eq!(staged_closure("fn f(flag: bool) { let _ = flag != false; }"), Some(true));
    assert_eq!(staged_closure("// !comment"), Some(true));
    assert_eq!(staged_closure("//! doc marker"), Some(true));
    assert_eq!(staged_closure("/* !comment */"), Some(true));
}

#[test]
fn shared_stage_proofs_only_erase_closed_modules() {
    let root = Path::new("stencils");
    let staged = root.join("../../quench-runtime/src/staged");
    let path = staged.join("numeric/arith.rs");
    let mut proofs = Proofs::default();
    let mut project = |body: &[u8]| {
        let raw = fnv128_bytes(FNV128_OFFSET_BASIS, body);
        proofs.dependency(root, &path, body, raw)
    };
    assert_eq!(project(b"#[inline] fn f() {}"), 0);
    for body in [
        "mod child; #[inline] fn f() {}",
        "fn f() { dispatch_static! { K, _ => a(), } }",
        "fn f() { include_bytes!(\"data\"); }",
        "#[cfg_attr(test, path = \"other.rs\")] mod child;",
    ] {
        assert_eq!(
            project(body.as_bytes()),
            fnv128_bytes(FNV128_OFFSET_BASIS, body.as_bytes())
        );
    }
    assert!(Scope::of(root, &staged.join("../outside.rs")).is_none());
}
