//! Node child-process conformance tests: module loader.

use super::*;
regression!(module_constructor_and_compile_preserve_receiver_exports_and_parent);

#[test]
fn application_internal_module_names_do_not_receive_node_bootstrap_transforms() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("package.json"),
        r#"{"type":"commonjs"}"#,
    )
    .unwrap();
    for (name, source) in [
        (
            "crypto/util.js",
            "const kHandle = Symbol('kHandle'); module.exports=[kHandle.description,Symbol.keyFor(kHandle)===undefined];",
        ),
        (
            "per_context/primordials.js",
            "module.exports='application-primordials';",
        ),
        (
            "bootstrap/realm.js",
            "module.exports=[typeof getInternalBinding,typeof getLinkedBinding];",
        ),
    ] {
        let file = directory.path().join("internal").join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, source).unwrap();
    }
    let source = format!(
        "const p={};console.log(JSON.stringify(['crypto/util','per_context/primordials','bootstrap/realm'].map(name=>require(p+'/internal/'+name+'.js'))));",
        serde_json::to_string(&directory.path().to_string_lossy()).unwrap()
    );
    compare_node_stream_source(&source);
}

#[test]
fn missing_internal_bindings_throw_native_module_errors_with_original_descriptors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-internal-binding-missing-error.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
