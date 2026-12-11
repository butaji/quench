use super::*;
use quench_runtime::{Engine, RootId, Runtime};

/// Reads `object[name]`, returning the key root and the value root.
fn rooted_property(
    runtime: &mut Runtime<NodeHost>,
    object: RootId,
    name: &str,
) -> (RootId, RootId) {
    let key = runtime.string_rooted(name);
    let value = runtime.get_property_rooted(object, key).unwrap();
    (key, value)
}

/// Writes a CommonJS entry module into a fresh temporary directory.
fn write_entry_module() -> (std::path::PathBuf, std::path::PathBuf) {
    let directory =
        std::env::temp_dir().join(format!("quench-module-root-test-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let filename = directory.join("main.cjs");
    std::fs::write(
        &filename,
        "require('node:module'); module.exports = { answer: 42 };",
    )
    .unwrap();
    let filename = std::fs::canonicalize(filename).unwrap();
    (directory, filename)
}

#[test]
fn shared_module_cache_roots_survive_collection_and_expire_on_fresh_execution() {
    let (directory, filename) = write_entry_module();
    let module_key = filename.to_string_lossy().into_owned();
    let host = NodeHost::new(vec!["quench".into()]).with_commonjs_entry(filename);
    let roots = host.shared_state();
    let mut runtime = Runtime::new(host);
    let program = Engine::specialize("", "module-root-lifecycle.js").unwrap();
    let mut previous = None;
    for _ in 0..2 {
        runtime.execute(&program).unwrap();
        if let Some(previous) = previous {
            assert!(!runtime.root_is_live(previous));
        }
        let cache = match roots.borrow().loader.commonjs_cache.unwrap() {
            crate::host::node_host::CommonJsCache::Bootstrap(cache) => cache,
            crate::host::node_host::CommonJsCache::Module(module) => {
                rooted_property(&mut runtime, module, "_cache").1
            }
        };
        let cached = rooted_property(&mut runtime, cache, &module_key).1;
        runtime.collect(&program).unwrap();
        let exports = rooted_property(&mut runtime, cached, "exports").1;
        let answer = rooted_property(&mut runtime, exports, "answer").1;
        assert_eq!(
            runtime.rooted_value(answer).unwrap().as_number(),
            Some(42.0)
        );
        assert!(runtime.release_root(exports));
        assert!(runtime.release_root(answer));
        previous = Some(cached);
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn canonical_process_root_survives_global_replacement_and_refreshes_with_the_vm() {
    let host = NodeHost::new(vec!["quench".into()]);
    let roots = host.shared_state();
    let mut runtime = Runtime::new(host);
    let program = Engine::specialize(
        "var original = process; globalThis.process = { replacement: true };",
        "process-root-lifecycle.js",
    )
    .unwrap();
    let mut previous = None;
    let mut previous_capture = None;
    for _ in 0..2 {
        runtime.execute(&program).unwrap();
        if let Some(previous) = previous {
            assert!(!runtime.root_is_live(previous));
        }
        let capture = roots.borrow().process.capture_state.unwrap();
        if let Some(previous_capture) = previous_capture {
            assert!(!runtime.root_is_live(previous_capture));
        }
        let cached = roots.borrow().process.module.unwrap();
        runtime.collect(&program).unwrap();
        assert!(runtime.root_is_live(cached));
        assert!(runtime.root_is_live(capture));
        let global = runtime.global_root().unwrap();
        let (original_key, original) = rooted_property(&mut runtime, global, "original");
        let (process_key, replacement) = rooted_property(&mut runtime, global, "process");
        assert_eq!(runtime.rooted_value(cached), runtime.rooted_value(original));
        assert_ne!(
            runtime.rooted_value(cached),
            runtime.rooted_value(replacement)
        );
        for root in [global, original_key, original, process_key, replacement] {
            assert!(runtime.release_root(root));
        }
        previous = Some(cached);
        previous_capture = Some(capture);
    }
}
