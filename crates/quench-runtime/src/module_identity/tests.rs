use super::*;
/// A name `normalized_text` borrows is the one `normalize` rebuilds.
#[test]
fn normalized_names_are_their_identity() {
    for name in [
        "/",
        "/tmp/a.mjs",
        "a/b.js",
        "/tmp/./a.mjs",
        "/tmp/sub/../a.mjs",
        "/tmp//a.mjs",
        "/tmp/a/",
        "./a.js",
        "../a.js",
        "",
        "a",
        "/..",
        "file:///tmp/a.mjs?x=/../one",
        "node:fs",
    ] {
        assert_eq!(
            normalized_text(name),
            normalize(Path::new(name)).text(),
            "{name:?}"
        );
    }
}

#[test]
fn url_queries_are_opaque_module_identity() {
    let a = normalize(Path::new("file:///tmp/a.mjs?x=/../one"));
    let b = normalize(Path::new("file:///tmp/one"));
    assert_ne!(a, b);
    assert_ne!(a, normalize(Path::new("file:///tmp/a.mjs?x=/one")));
    assert_eq!(a.text(), "file:///tmp/a.mjs?x=/../one");
    assert_eq!(
        normalize(Path::new("/tmp/sub/../a.mjs")),
        normalize(Path::new("/tmp/a.mjs"))
    );
}
