use super::*;

#[test]
fn digest_matches_the_byte_fold_at_every_split() {
    use crate::fnv::{FNV128_OFFSET_BASIS, FNV128_PRIME, fnv128_bytes};
    let bytes = b"@row_1: #42 !2 { 1234567890 }\n";
    let mut expected = FNV128_OFFSET_BASIS;
    for end in 0..=bytes.len() {
        for split in 0..=end {
            let head = fnv128_bytes(FNV128_OFFSET_BASIS, &bytes[..split]);
            assert_eq!(fnv128_bytes(head, &bytes[split..end]), expected);
        }
        if let Some(&byte) = bytes.get(end) {
            expected = (expected ^ u128::from(byte)).wrapping_mul(FNV128_PRIME);
        }
    }
}

#[test]
fn fields_are_length_delimited() {
    let mut whole = Fnv128::new();
    whole.field("row λ".as_bytes());
    let mut separate = Fnv128::new();
    separate.field(b"row");
    separate.field(" λ".as_bytes());
    assert_ne!(whole.0, separate.0);
}

#[test]
fn shared_prefixes_match_direct_composition_across_branches() {
    let path = std::env::temp_dir().join(format!("quench-prefix-{}", std::process::id()));
    let body = b"same file";
    fs::write(&path, body).unwrap();
    let mut files = Sources::new();
    for branch in ["a", "a", "b", "b", "a"] {
        let mut direct = Inputs::new();
        direct.field(Path::new(branch), b"prefix");
        let mut cached = direct;
        direct.field(&path, body);
        files.add(&mut cached, &path);
        assert_eq!(direct.0.0, cached.0.0);
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn shard_keys_require_a_complete_matching_stamp() {
    let input = "a".repeat(DIGEST_WIDTH);
    let key = "b".repeat(DIGEST_WIDTH);
    assert_eq!(
        History::read(&format!("{input} {key}")).lookup(&input),
        Some(key.as_str())
    );
    for stamp in [
        key.clone(),
        format!("{input} "),
        format!("{input} 12"),
        format!("{input} {}", "z".repeat(DIGEST_WIDTH)),
        format!("{key} {key}"),
    ] {
        assert_eq!(History::read(&stamp).lookup(&input), None);
    }
}

#[test]
fn rollback_promotes_the_previous_object_and_bounds_retention() {
    let mut text = String::new();
    for (input, hit, retained) in [
        (1, false, None),
        (2, false, Some(1)),
        (2, true, Some(1)),
        (1, true, Some(2)),
        (3, false, Some(1)),
        (2, false, Some(3)),
    ] {
        let history = History::read(&text);
        let inputs = format!("{input:0DIGEST_WIDTH$x}");
        let key = format!("{:0DIGEST_WIDTH$x}", input + 10);
        assert_eq!(history.lookup(&inputs), hit.then_some(key.as_str()));
        let old = history.record(&inputs, &key, |next| text = next);
        assert_eq!(
            old,
            retained
                .map(|n| format!("{:0DIGEST_WIDTH$x}", n + 10))
                .as_deref()
        );
        assert!(text.lines().count() <= 2);
    }
}

#[test]
fn discovery_binds_raw_source_and_generated_inputs() {
    let path = std::env::temp_dir().join(format!("quench-input-{}.rs", std::process::id()));
    let digest = |text, rule: &str, name: &str| {
        fs::write(&path, text).unwrap();
        let mut files = Sources::new();
        let mut shard = Inputs::new();
        files.add(&mut shard, &path);
        let deps = files
            .dependencies(rule, &BTreeSet::new(), Some(&[EnvFile(name, path.clone())]))
            .unwrap();
        (shard.0.0, deps.0.0)
    };
    let (shard, graph) = digest("a", "rule", "instances");
    let (same, changed) = digest("a // comment", "rule", "instances");
    assert_eq!(shard, same);
    assert_ne!(graph, changed);
    assert_ne!(graph, digest("a", "changed", "instances").1);
    assert_ne!(graph, digest("a", "rule", "calls").1);
    fs::remove_file(&path).unwrap();
    assert!(
        Sources::new()
            .dependencies("rule", &BTreeSet::from([path]), None)
            .is_none()
    );
}

#[test]
fn generated_inputs_and_flags_distinguish_siblings() {
    let compiler = Path::new("rustc");
    let mut family = Inputs::new();
    let mut files = Sources::new();
    files.add(&mut family, Path::new(file!()));
    let mut left = family;
    files.add(&mut left, Path::new(file!()));
    let plain = Invocation::new(compiler, &[]);
    let fixed = Invocation::new(compiler, &["--cfg=fixed_rows".into()]);
    let key = plain.fingerprint(left);
    assert_ne!(key, plain.fingerprint(family));
    assert_ne!(key, fixed.fingerprint(left));
    assert_ne!(plain.object(""), fixed.object(""));
    assert_eq!(key, plain.fingerprint(left));
}

#[test]
fn partial_invocations_match_the_whole_command_at_every_split() {
    let compiler = Path::new("rustc");
    let args = ["--target", "aarch64-apple-darwin", "-C", "target-cpu=native"].map(String::from);
    let whole = Invocation::new(compiler, &args);
    for at in 0..=args.len() {
        let part = Invocation::new(compiler, &args[..at]).with_args(&args[at..]);
        assert_eq!(whole.object(""), part.object(""));
        assert_eq!(whole.fingerprint(Inputs::new()), part.fingerprint(Inputs::new()));
    }
}

#[test]
fn canonical_spaces_stop_at_comments_and_preserve_literal_contents() {
    for source in [
        &b"row r#\"a  b\"# next"[..],
        b"  row /* gap */ r#\"a  b\"# // gap\n next ",
        b"row\tr#\"a  b\"#\r\nnext /* tail */",
    ] {
        assert_eq!(tokens(source), b"row r#\"a  b\"# next");
    }
    assert_eq!(tokens(b"a / b // tail"), b"a / b");
    assert_eq!(tokens(b"a /* tail */"), b"a");
}

#[test]
fn indentation_folds_only_ascii_whitespace() {
    for byte in 0..=b' ' {
        let source = [b'a', byte, b' ', b' ', b'b'];
        let preserved = [b'a', byte, b' ', b'b'];
        let expected: &[u8] = if byte.is_ascii_whitespace() {
            b"a b"
        } else {
            &preserved
        };
        assert_eq!(tokens(&source), expected);
    }
}

#[test]
fn a_closed_leaf_edit_changes_shard_and_library_but_not_discovery() {
    let dir = std::env::temp_dir().join(format!("quench-leaf-{}", std::process::id()));
    let path = dir.join("stencils/numeric/math.rs");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let keys = |body: &str| {
        fs::write(&path, body).unwrap();
        let mut files = Sources::new();
        files.root = dir.join("stencils");
        let paths = BTreeSet::from([path.clone()]);
        let graph = files.dependencies("rule", &paths, Some(&[])).unwrap();
        let library = files.dependencies("rule", &paths, None).unwrap();
        let mut shard = Inputs::new();
        files.add(&mut shard, &path);
        (graph.0.0, library.0.0, shard.0.0)
    };
    let first = keys("fn f() { dispatch_static! { K, _ => a(), } }");
    let next = keys("fn f() { dispatch_static! { K, _ => b(), } }");
    assert_eq!(first.0, next.0);
    assert_ne!(first.1, next.1);
    assert_ne!(first.2, next.2);
    assert_ne!(next.0, keys("mod child;").0);
    assert_ne!(keys("mod child;").0, keys("mod other;").0);
    fs::remove_file(&path).unwrap();
    fs::remove_dir(path.parent().unwrap()).unwrap();
    fs::remove_dir(dir.join("stencils")).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn family_proofs_bind_order_paths_and_exact_content() {
    let dir = std::env::temp_dir().join(format!("quench-family-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let rust = dir.join("row.rs");
    let link = dir.join("edge.rlib");
    let other = dir.join("facts.rlib");
    fs::write(&rust, "fn run() {}").unwrap();
    for path in [&link, &other] {
        fs::write(path, [0, 255]).unwrap();
    }
    let fold = |paths: [&PathBuf; 2], hit| {
        let mut files = Sources::load(&dir);
        let prefix = files.prefix([paths[0].clone()].into());
        let digest = files.family(&prefix, paths[1..].iter().copied());
        assert_eq!(matches!(files.files[&rust].body, Body::Rust(_)), hit);
        let mut expected = Inputs::new();
        for path in paths {
            let bytes = fs::read(path).unwrap();
            let body = if path == &rust { tokens(&bytes) } else { bytes };
            expected.field(path, &body);
        }
        assert_eq!(digest.0.0, expected.0.0);
        files.save(&dir);
        digest.0.0
    };
    let pair = [&rust, &link];
    let first = fold(pair, false);
    assert_eq!(first, fold(pair, true));
    fs::write(&rust, "fn run() {} // moved").unwrap();
    assert_eq!(first, fold(pair, false));
    fs::write(&link, [0, 254]).unwrap();
    assert_ne!(first, fold(pair, true));
    assert_ne!(first, fold([&rust, &other], true));
    assert_ne!(first, fold([&other, &rust], false));
    fs::write(&rust, "fn changed() {}").unwrap();
    assert_ne!(first, fold([&other, &rust], false));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn expansion_requires_the_same_rule_input_and_output() {
    let dir = std::env::temp_dir().join(format!("quench-expansion-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let output = dir.join("generated.rs");
    let run = |rule, source, hit| {
        let mut files = Sources::load(&dir);
        let render: fn(&str) -> String = if rule == 1 {
            str::to_owned
        } else {
            str::to_uppercase
        };
        let expand: fn(&str) -> String = if hit {
            |_| panic!("expanded a proven input")
        } else {
            render
        };
        files
            .generate(&output, Fnv128(rule), source, expand)
            .unwrap();
        let mut bound = Inputs::new();
        files.bind(&mut bound, &output).unwrap();
        let mut fresh = Inputs::new();
        Sources::new().bind(&mut fresh, &output).unwrap();
        assert_eq!(bound.0.0, fresh.0.0);
        assert_eq!(fs::read_to_string(&output).unwrap(), render(source));
        files.save(&dir);
    };
    run(1, "a", false);
    run(1, "a", true);
    run(1, "a", true);
    fs::write(&output, "b").unwrap();
    run(1, "a", false);
    fs::remove_file(&output).unwrap();
    run(1, "a", false);
    run(2, "a", false);
    run(2, "a // changed", false);
    run(2, "a // changed", true);
    fs::remove_dir_all(dir).unwrap();
}
