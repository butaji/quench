//! Source entry, argv and Wasm export selection through one executable.
#![cfg(all(feature = "source", feature = "wasm"))]
use std::path::Path;
use std::process::{Command, Output};

fn invoke(file: &Path, export: Option<&str>, args: &[&str]) -> Output {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_quench"));
    cli.env_remove("NODE_OPTIONS").arg("--no-jit");
    if let Some(name) = export {
        cli.arg(format!("--invoke={name}"));
    }
    cli.arg(file).args(args).output().expect("run quench")
}

#[test]
fn one_executable_runs_all_three_sources() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shared-cli");
    std::fs::create_dir_all(&root).unwrap();
    let sources = [
        ("entry.lua", "print(arg[1] - arg[2])", None),
        (
            "entry.js",
            "console.log(process.argv[2] - process.argv[3])",
            None,
        ),
        (
            "entry.wat",
            r#"(module (func (export "sub") (param i32 i32) (result i32)
            local.get 0 local.get 1 i32.sub))"#,
            Some("sub"),
        ),
    ];
    for (name, source, export) in sources {
        let file = root.join(name);
        std::fs::write(&file, source).unwrap();
        let output = invoke(&file, export, &["19", "7"]);
        assert!(output.status.success(), "{name}: {output:?}");
        assert_eq!(output.stdout, b"12\n", "{name}");
    }
}

#[test]
fn binary_export_uses_its_signature_and_rejects_non_functions() {
    let source = r#"(module (memory (export "memory") 1)
        (func (export "id") (param i64) (result i64) local.get 0))"#;
    let buffer = wast::parser::ParseBuffer::new(source).unwrap();
    let mut module = wast::parser::parse::<wast::Wat<'_>>(&buffer).unwrap();
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shared-cli.wasm");
    std::fs::write(&file, module.encode().unwrap()).unwrap();
    let output = invoke(&file, Some("id"), &["4294967296"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"4294967296\n");
    for (name, args) in [
        ("memory", &["1"][..]),
        ("missing", &["1"]),
        ("id", &[]),
        ("id", &["no"]),
    ] {
        let output = invoke(&file, Some(name), args);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        assert!(output.stdout.is_empty());
    }
}

#[cfg(feature = "jit")]
#[path = "support/aot_compile.rs"]
mod aot_compile;

/// Check the emitted control flow as well as the solved facts. A folded
/// back edge must still leave a valid path to each observable exit.
#[cfg(feature = "jit")]
#[test]
fn counted_initialization_images_preserve_both_exits() {
    check_scalar_images(
        "counted-initialization",
        include_bytes!("../../../quench-bench/primitives/cd/vector_loop_alloc.js"),
        include_bytes!("../../../quench-bench/primitives/cd/vector_loop_alloc.lua"),
        include_str!("../../../quench-bench/primitives/cd/vector_loop_alloc.wat"),
        &[
            (&[], "0", "0\n"),
            (&["run"], "18000", "7\n"),
            (&["run", "alt"], "9", "7\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn checked_growth_keeps_initial_values_and_guarded_writes() {
    check_scalar_images(
        "checked-growth",
        include_bytes!("../../../quench-bench/primitives/cd/checked_growth.js"),
        include_bytes!("../../../quench-bench/primitives/cd/checked_growth.lua"),
        include_str!("../../../quench-bench/primitives/cd/checked_growth.wat"),
        &[(&[], "0", "1280\n"), (&["run"], "1", "1536\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn helper_reads_live_initializer_after_the_call_boundary() {
    check_scalar_images(
        "initializer-read",
        include_bytes!("../../../quench-bench/primitives/cd/initializer_read.js"),
        include_bytes!("../../../quench-bench/primitives/cd/initializer_read.lua"),
        include_str!("../../../quench-bench/primitives/cd/initializer_read.wat"),
        &[(&[], "0", "10\n"), (&["run"], "1", "11\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn replacement_preserves_the_selected_storage_across_calls() {
    check_scalar_images(
        "replace-storage",
        include_bytes!("../../../quench-bench/primitives/cd/replace_storage.js"),
        include_bytes!("../../../quench-bench/primitives/cd/replace_storage.lua"),
        include_str!("../../../quench-bench/primitives/cd/replace_storage.wat"),
        &[(&[], "0", "40\n"), (&["run"], "1", "24\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn conditional_replacement_preserves_the_counter_but_changes_the_bound() {
    check_scalar_images(
        "counter-growth",
        include_bytes!("../../../quench-bench/primitives/cd/counter_growth.js"),
        include_bytes!("../../../quench-bench/primitives/cd/counter_growth.lua"),
        include_str!("../../../quench-bench/primitives/cd/counter_growth.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "40\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn conditional_replacement_through_a_constructor_preserves_the_counter() {
    check_scalar_images(
        "factory-growth",
        include_bytes!("../../../quench-bench/primitives/cd/factory_growth.js"),
        include_bytes!("../../../quench-bench/primitives/cd/factory_growth.lua"),
        include_str!("../../../quench-bench/primitives/cd/factory_growth.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "40\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn unread_indexed_writes_after_replacement_preserve_capacity() {
    check_scalar_images(
        "index-growth",
        include_bytes!("../../../quench-bench/primitives/cd/index_growth.js"),
        include_bytes!("../../../quench-bench/primitives/cd/index_growth.lua"),
        include_str!("../../../quench-bench/primitives/cd/index_growth.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "40\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn final_index_survives_replacement_before_the_write() {
    check_scalar_images(
        "last-growth",
        include_bytes!("../../../quench-bench/primitives/cd/last_growth.js"),
        include_bytes!("../../../quench-bench/primitives/cd/last_growth.lua"),
        include_str!("../../../quench-bench/primitives/cd/last_growth.wat"),
        &[(&[], "0", "11\n"), (&["run"], "1", "21\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn copy_limit_can_be_read_from_the_filled_buffer() {
    check_scalar_images(
        "copy-length",
        include_bytes!("../../../quench-bench/primitives/cd/copy_length.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_length.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_length.wat"),
        &[(&[], "0", "3\n"), (&["run"], "1", "5\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn copy_source_can_be_read_through_a_private_owner() {
    check_scalar_images(
        "copy-nested",
        include_bytes!("../../../quench-bench/primitives/cd/copy_nested.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_nested.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_nested.wat"),
        &[(&[], "0", "3\n"), (&["run"], "1", "5\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn copy_source_and_bound_share_a_private_owner() {
    check_scalar_images(
        "copy-owner-bound",
        include_bytes!("../../../quench-bench/primitives/cd/copy_owner_bound.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_owner_bound.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_owner_bound.wat"),
        &[(&[], "0", "3\n"), (&["run"], "1", "5\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn copy_replacement_is_observed_through_the_same_owner() {
    check_scalar_images(
        "copy-publish",
        include_bytes!("../../../quench-bench/primitives/cd/copy_publish.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_publish.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_publish.wat"),
        &[(&[], "0", "3\n"), (&["run"], "1", "5\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn copy_capacity_survives_disjoint_indexed_writes() {
    check_scalar_images(
        "copy-capacity",
        include_bytes!("../../../quench-bench/primitives/cd/copy_capacity.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_capacity.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_capacity.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn copy_source_survives_sibling_counter_initialization() {
    check_scalar_images(
        "copy-counter",
        include_bytes!("../../../quench-bench/primitives/cd/copy_counter.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_counter.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_counter.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn copy_crosses_a_proven_growth_guard() {
    check_scalar_images(
        "copy-guard",
        include_bytes!("../../../quench-bench/primitives/cd/copy_guard.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_guard.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_guard.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn copy_crosses_a_checked_offset_comparison() {
    check_scalar_images(
        "copy-offset",
        include_bytes!("../../../quench-bench/primitives/cd/copy_offset.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_offset.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_offset.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn copy_guard_recovers_counter_from_private_owner() {
    check_scalar_images(
        "copy-last",
        include_bytes!("../../../quench-bench/primitives/cd/copy_last.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_last.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_last.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn growth_compares_stored_counter_and_nested_capacity() {
    check_scalar_images(
        "copy-limit-guard",
        include_bytes!("../../../quench-bench/primitives/cd/copy_limit_guard.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_limit_guard.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_limit_guard.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn growth_copies_into_a_fresh_call_result() {
    check_scalar_images(
        "copy-factory",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
    check_scalar_images(
        "copy-factory-assigned",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_assigned.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_assigned.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_assigned.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn capacity_survives_an_indexed_write_before_publication() {
    check_scalar_images(
        "copy-factory-write",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_write.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_write.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_write.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn capacity_survives_a_computed_index_write_before_publication() {
    check_scalar_images(
        "copy-factory-offset",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_offset.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_offset.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_offset.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn capacity_survives_a_computed_index_write_through_published_storage() {
    check_scalar_images(
        "copy-factory-published",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_published.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_published.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_published.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn capacity_survives_a_computed_index_write_after_the_guard() {
    check_scalar_images(
        "copy-factory-outside",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_outside.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_outside.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_outside.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn capacity_survives_an_index_loaded_from_the_owner() {
    check_scalar_images(
        "copy-factory-sibling",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_sibling.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_sibling.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_sibling.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn capacity_survives_an_unobserved_owner_assignment() {
    check_scalar_images(
        "copy-factory-counter",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_counter.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_counter.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_counter.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn capacity_survives_a_counter_increment() {
    check_scalar_images(
        "copy-factory-step",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_step.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_step.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_step.wat"),
        &[(&[], "0", "6\n"), (&["run"], "1", "10\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn observe_owner_counter_after_private_publication() {
    check_scalar_images(
        "copy-factory-observe",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_observe.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_observe.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_observe.wat"),
        &[(&[], "0", "5\n"), (&["run"], "1", "7\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn observe_owner_counter_after_indexed_append() {
    check_scalar_images(
        "copy-factory-append",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_append.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_append.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_append.wat"),
        &[(&[], "0", "5\n"), (&["run"], "1", "7\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn observe_owner_counter_after_empty_storage_guard() {
    check_scalar_images(
        "copy-factory-empty",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_empty.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_empty.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_empty.wat"),
        &[(&[], "0", "5\n"), (&["run"], "1", "7\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn nested_entry_uses_its_settled_frame_and_preserves_early_reads() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nested-entry");
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("lookup.cjs");
    let image = root.join("lookup");
    std::fs::write(
        &file,
        r#"const modules = {}, loaded = {};
           function lookup(name) {
               const owner = {exports: {}};
               modules[name](owner, owner.exports);
               return owner.exports.x;
           }
           modules.cd = function(owner, child) { child.x = 24; };
           console.log(lookup('cd'));"#,
    )
    .unwrap();
    let built = aot_compile::compile_experiment(&file, &image);
    assert!(built.status.success(), "{built:?}");
    for out in [invoke(&file, None, &[]), Command::new(&image).output().unwrap()] {
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"24\n");
    }

    let early = root.join("early.cjs");
    let image = root.join("early");
    std::fs::write(
        &early,
        "function read() { return value; } console.log(read()); const value = 24;",
    )
    .unwrap();
    let out = invoke(&early, None, &[]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("ReferenceError"));
    let built = aot_compile::compile_experiment(&early, &image);
    if built.status.success() {
        let out = Command::new(&image).output().unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("ReferenceError"));
    } else {
        assert!(built.stderr.starts_with(b"refused:"), "{built:?}");
    }
}

#[cfg(feature = "jit")]
#[test]
fn membership_tracks_presence_independently_of_value() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("membership");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    let cases = [
        ("undefined.js", "const o={x:undefined};", ["1", "1"], true),
        (
            "conditional.js",
            "const o={}; if(process.argv[2]) o.x=1;",
            ["0", "1"],
            false,
        ),
        (
            "prototype.js",
            "const o={}; Object.prototype.x=1;",
            ["1", "1"],
            false,
        ),
        (
            "deleted.js",
            "const o={x:1}; delete o.x;",
            ["0", "0"],
            false,
        ),
    ];
    check_source_images(
        &root,
        cases.map(|(name, setup, expected, required)| {
            let source = format!("{setup} console.log('x' in o ? 1 : 0);");
            (name, source, expected, required)
        }),
    );
}

#[cfg(feature = "jit")]
#[test]
fn membership_order_requires_a_single_entry_and_no_earlier_write() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("membership-order");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    check_source_images(
        &root,
        [
            (
                "before-both.js",
                "const o={}; const n='x' in o ? 24 : 26; o.x=1; o.x=2; console.log(n);"
                    .to_owned(),
                ["26", "26"],
                true,
            ),
            (
                "between.js",
                "const o={}; o.x=1; const n='x' in o ? 24 : 26; o.x=2; console.log(n);"
                    .to_owned(),
                ["24", "24"],
                false,
            ),
            (
                "other-body.js",
                "const o={}; function g(){o.x=1;} if(process.argv[2])g();
                 const n='x' in o ? 24 : 26; o.x=1; o.x=2; console.log(n);"
                    .to_owned(),
                ["26", "24"],
                false,
            ),
            (
                "earlier-alias.js",
                "const o={}, a=o; if(process.argv[2]) a.x=1;
                 const n='x' in o ? 24 : 26; o.x=1; console.log(n);"
                    .to_owned(),
                ["26", "24"],
                false,
            ),
            (
                "second-call.js",
                "const o={}; function f(v){if(!('x' in o))o.x=v; return o.x;}
                 f(24); console.log(f(26));"
                    .to_owned(),
                ["24", "24"],
                false,
            ),
            (
                "backedge.js",
                "const o={}; let n=0;
                 for(let i=0;i<2;i++){if('x' in o)n++; o.x=1;} console.log(n);"
                    .to_owned(),
                ["1", "1"],
                false,
            ),
            (
                "builtin.js",
                "const o={}; const n='toString' in o ? 24 : 26;
                 o.toString=1; console.log(n);"
                    .to_owned(),
                ["24", "24"],
                false,
            ),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn replacement_preserves_match_state_and_extra_results() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("replacement");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    check_source_images(
        &root,
        [
            (
                "aliased.js",
                "const re=/^x/, copy=re; copy.lastIndex=24;
                 'cd'.replace(re,''); console.log(copy.lastIndex);"
                    .to_owned(),
                ["24", "24"],
                false,
            ),
            (
                "observed-key.js",
                "const registry={cd:24}, r=RegExp;
                 const key=process.argv[2]?'lastMatch':'rightContext';
                 const name='./cd'.replace(/^../,'');
                 console.log(r[key]===name?registry[name]:26);"
                    .to_owned(),
                ["24", "26"],
                false,
            ),
            (
                "match.js",
                "const x='cd'.replace(/^c/,'');console.log(RegExp.lastMatch==='c'?24:26);"
                    .to_owned(),
                ["24", "24"],
                false,
            ),
            (
                "exec.js",
                "RegExp.prototype.exec=function(){return ['cd']};
                 const x='cd'.replace(/^x/,'');console.log(x==='cd'?24:26);"
                    .to_owned(),
                ["26", "26"],
                false,
            ),
            (
                "conditional.js",
                "const x=(process.argv[2]?'cd':'xx').replace(/^x/,'');
                 console.log(x==='cd'?24:26);"
                    .to_owned(),
                ["26", "24"],
                false,
            ),
            (
                "count.lua",
                "local x,n=string.gsub('cd','^%./',''); print(n)".to_owned(),
                ["0", "0"],
                true,
            ),
            (
                "tail-count.lua",
                "local function f() return string.gsub('cd','^%./','') end local x,n=f(); print(n)"
                    .to_owned(),
                ["0", "0"],
                true,
            ),
            (
                "hit-pair.lua",
                "local x,n=string.gsub('./cd','^%./',''); print(x=='cd' and n or 26)".to_owned(),
                ["1", "1"],
                true,
            ),
            (
                "hit.lua",
                "local x,n=string.gsub('./cd','^%./',''); print(n)".to_owned(),
                ["1", "1"],
                false,
            ),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn omitted_parameters_preserve_evaluation_and_descendant_reads() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("unused-formal-observers");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    check_source_images(
        &root,
        [
            (
                "copied.js",
                "function f(e){class X{} e.x=24;} const e={};f(e);console.log(e.x);"
                    .to_owned(),
                ["24", "24"],
                true,
            ),
            (
                "occupied.js",
                "function f(m,e){class X{} e.x=24;} const m={exports:{}};
                 f(m,m.exports);console.log(m.exports.x?24:26);"
                    .to_owned(),
                ["24", "24"],
                false,
            ),
            (
                "effect.js",
                "function f(m,e){function g(){} e.x=24;}
                 const m={v:24},e={}; f((m.v=26,m),e); console.log(m.v);"
                    .to_owned(),
                ["26", "26"],
                false,
            ),
            (
                "capture.js",
                "function f(m,e){function g(){return ()=>m.v;} e.x=g()();}
                 const m={v:process.argv[2]?26:24},e={}; f(m,e);console.log(e.x);"
                    .to_owned(),
                ["24", "26"],
                false,
            ),
            (
                "capture.lua",
                "local function f(m,e) local function g() return function() return m.v end end e.x=g()() end
                 local m,e={v=arg[1] and 26 or 24},{} f(m,e) print(e.x)"
                    .to_owned(),
                ["24", "26"],
                false,
            ),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn callback_cell_requires_a_stable_binding() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("callback-rebind");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    check_source_images(
        &root,
        [
            (
                "local.lua",
                "local function visit(fn) fn() end
                 local function f() local r={x=0} visit(function() r.x=24 end)
                 r={x=26} return r.x end
                 local n=0 for i=1,2 do n=f() end print(n)"
                    .to_owned(),
                ["26", "26"],
                false,
            ),
            (
                "capture.js",
                "function visit(fn){fn();} function f(){var r={x:0};
                 visit(()=>{r={x:26};});return r.x;}
                 let n=0;for(let i=0;i<2;i++) n=f();console.log(n);"
                    .to_owned(),
                ["26", "26"],
                false,
            ),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn synchronous_callback_reads_the_current_activation() {
    check_scalar_images(
        "callback-cell",
        include_bytes!("../../../quench-bench/primitives/cd/callback_cell.js"),
        include_bytes!("../../../quench-bench/primitives/cd/callback_cell.lua"),
        include_str!("../../../quench-bench/primitives/cd/callback_cell.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn synchronous_callbacks_share_a_capture_without_a_local_read() {
    check_scalar_images(
        "callback-pair",
        include_bytes!("../../../quench-bench/primitives/cd/callback_pair.js"),
        include_bytes!("../../../quench-bench/primitives/cd/callback_pair.lua"),
        include_str!("../../../quench-bench/primitives/cd/callback_pair.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn callback_uses_the_solved_argument_window() {
    check_scalar_images(
        "callback-result",
        include_bytes!("../../../quench-bench/primitives/cd/callback_result.js"),
        include_bytes!("../../../quench-bench/primitives/cd/callback_result.lua"),
        include_str!("../../../quench-bench/primitives/cd/callback_result.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn zero_result_callbacks_compose_with_a_checked_result() {
    check_scalar_images(
        "callback-check",
        include_bytes!("../../../quench-bench/primitives/cd/callback_check.js"),
        include_bytes!("../../../quench-bench/primitives/cd/callback_check.lua"),
        include_str!("../../../quench-bench/primitives/cd/callback_check.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn tail_calls_forward_the_zero_result_demand() {
    check_scalar_images(
        "callback-tail",
        include_bytes!("../../../quench-bench/primitives/cd/callback_tail.js"),
        include_bytes!("../../../quench-bench/primitives/cd/callback_tail.lua"),
        include_str!("../../../quench-bench/primitives/cd/callback_tail.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn tree_key_keeps_the_identity_of_a_linked_record() {
    check_scalar_images(
        "tree-key",
        include_bytes!("../../../quench-bench/primitives/cd/tree_key.js"),
        include_bytes!("../../../quench-bench/primitives/cd/tree_key.lua"),
        include_str!("../../../quench-bench/primitives/cd/tree_key.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn optional_node_preserves_identity_and_absence() {
    let js = include_str!("../../../quench-bench/primitives/cd/tree_identity.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/tree_identity.lua");
    let wat = include_str!("../../../quench-bench/primitives/cd/tree_identity.wat");
    let cases: &[(&[&str], &str, &str)] = &[(&[], "0", "24\n"), (&["run"], "1", "26\n")];
    check_scalar_images("tree-identity", js.as_bytes(), lua.as_bytes(), wat, cases);
    check_scalar_images(
        "tree-absence",
        js.replace("current === node", "current !== undefined").replace("node.key.x", "26").as_bytes(),
        lua.replace("current == node", "current ~= nil").replace("node.key.x", "26").as_bytes(),
        wat,
        cases,
    );
    check_scalar_images(
        "tree-stored-identity",
        js.replace("return current === node", "const same = node === current; return same").as_bytes(),
        lua.replace("if current == node", "local same = node == current\n    if same").as_bytes(),
        wat,
        cases,
    );
}

#[cfg(feature = "jit")]
#[test]
fn guarded_record_read_follows_the_equal_edge() {
    let js = include_str!("../../../quench-bench/primitives/cd/tree_guarded_read.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/tree_guarded_read.lua");
    let wat = include_str!("../../../quench-bench/primitives/cd/tree_guarded_read.wat");
    let cases: &[(&[&str], &str, &str)] = &[(&[], "0", "24\n"), (&["run"], "1", "26\n")];
    check_scalar_images("guarded-record", js.as_bytes(), lua.as_bytes(), wat, cases);
    check_scalar_images(
        "guarded-record-reversed",
        js.replace("current === node ? current.key.x : 24", "node !== current ? 24 : current.key.x").as_bytes(),
        lua.replace("if current == node then return current.key.x end\n    return 24",
                    "if node ~= current then return 24 else return current.key.x end").as_bytes(),
        wat,
        cases,
    );
}

#[cfg(feature = "jit")]
#[test]
fn record_presence_does_not_cross_inequality_or_reassignment() {
    let js = include_str!("../../../quench-bench/primitives/cd/tree_guarded_read.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/tree_guarded_read.lua");
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("record-presence");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    for (name, source) in [
        ("different.js", js.replace("current === node", "current !== node")),
        ("different.lua", lua.replace("current == node", "current ~= node")),
        ("saved.js", js.replace("const current", "let current")
            .replace("return current ===", "const saved = current; current = node; return current ===")
            .replace("current.key", "saved.key")),
        ("saved.lua", lua.replace("if current ==", "local saved = current; current = node; if current ==")
            .replace("current.key", "saved.key")),
    ] {
        let file = root.join(name);
        let image = root.join(format!("{name}.out"));
        std::fs::write(&file, source).unwrap();
        let check = |out: Output| {
            assert!(out.status.code().is_some_and(|code| code != 0) && !out.stderr.is_empty(), "{name} {out:?}");
        };
        check(invoke(&file, None, &[]));
        let built = aot_compile::compile_experiment(&file, &image);
        if built.status.success() {
            check(Command::new(image).output().unwrap());
        } else {
            assert!(built.stderr.starts_with(b"refused:"), "{name} {built:?}");
        }
    }
}

#[cfg(feature = "jit")]
#[test]
fn tested_link_replaces_its_receiver_on_the_loop_backedge() {
    check_scalar_images(
        "tree-minimum",
        include_bytes!("../../../quench-bench/primitives/cd/tree_minimum.js"),
        include_bytes!("../../../quench-bench/primitives/cd/tree_minimum.lua"),
        include_str!("../../../quench-bench/primitives/cd/tree_minimum.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn retired_default_fields_preserve_private_state_identity() {
    check_scalar_images(
        "tree-state",
        include_bytes!("../../../quench-bench/primitives/cd/tree_state.js"),
        include_bytes!("../../../quench-bench/primitives/cd/tree_state.lua"),
        include_str!("../../../quench-bench/primitives/cd/tree_state.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn literal_ordinals_and_guest_keys_select_the_same_elements() {
    check_scalar_images(
        "literal-visit",
        include_bytes!("../../../quench-bench/primitives/cd/literal_visit.js"),
        include_bytes!("../../../quench-bench/primitives/cd/literal_visit.lua"),
        include_str!("../../../quench-bench/primitives/cd/literal_visit.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn fused_call_returns_the_result_after_reusing_a_record_temporary() {
    check_scalar_images(
        "record-visit",
        include_bytes!("../../../quench-bench/primitives/cd/record_visit.js"),
        include_bytes!("../../../quench-bench/primitives/cd/record_visit.lua"),
        include_str!("../../../quench-bench/primitives/cd/record_visit.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn optional_record_initializer_preserves_absence_and_identity() {
    check_scalar_images(
        "optional-key",
        include_bytes!("../../../quench-bench/primitives/cd/optional_key.js"),
        include_bytes!("../../../quench-bench/primitives/cd/optional_key.lua"),
        include_str!("../../../quench-bench/primitives/cd/optional_key.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn float_proof_survives_record_and_call() {
    check_scalar_images(
        "float-relay",
        include_bytes!("../../../quench-bench/primitives/cd/float_relay.js"),
        include_bytes!("../../../quench-bench/primitives/cd/float_relay.lua"),
        include_str!("../../../quench-bench/primitives/cd/float_relay.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn float_literals_preserve_subtype_across_join() {
    check_scalar_images(
        "float-choice",
        include_bytes!("../../../quench-bench/primitives/cd/float_choice.js"),
        include_bytes!("../../../quench-bench/primitives/cd/float_choice.lua"),
        include_str!("../../../quench-bench/primitives/cd/float_choice.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn capacity_guard_requires_the_same_unmodified_child() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("guard-mutations");
    std::fs::create_dir_all(&root).unwrap();
    let source = include_str!("../../../quench-bench/primitives/cd/guard_order.lua");
    let insert = |body: &str| source.replace("then return", &format!("then {body} return"));
    check_source_images(&root, [
        ("reverse.lua", source.replace("v.storage.n < v.last", "v.last > v.storage.n"), ["24", "26"], true),
        ("replace.lua", insert("v.storage = alloc(16);"), ["24", "32"], true),
        ("alias.lua", insert("local a = v.storage; a.n = 17;"), ["24", "34"], false),
    ]);
}

#[cfg(feature = "jit")]
#[test]
fn counted_initialization_preserves_observable_builder_calls() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("init-counter-effects");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    let lua = include_str!("../../../quench-bench/primitives/cd/init_counter.lua");
    let js = include_str!("../../../quench-bench/primitives/cd/init_counter.js");
    let expected = ["0", "10\n18000"];
    check_source_images(&root, [
        ("effect.lua", lua.replace("local t = {}", "print(n); local t = {}"), expected, false),
        ("effect.js", js.replace("const t = {};", "console.log(n); const t = {};"), expected, false),
    ]);
}

#[cfg(feature = "jit")]
#[test]
fn counted_updates_survive_private_builder_initialization() {
    check_scalar_images(
        "init-counter",
        include_bytes!("../../../quench-bench/primitives/cd/init_counter.js"),
        include_bytes!("../../../quench-bench/primitives/cd/init_counter.lua"),
        include_str!("../../../quench-bench/primitives/cd/init_counter.wat"),
        &[(&[], "0", "0\n"), (&["run"], "18000", "18000\n"), (&["run", "alt"], "9", "9\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn capacity_guard_keeps_the_left_operand_bound() {
    check_scalar_images(
        "guard-order",
        include_bytes!("../../../quench-bench/primitives/cd/guard_order.js"),
        include_bytes!("../../../quench-bench/primitives/cd/guard_order.lua"),
        include_str!("../../../quench-bench/primitives/cd/guard_order.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn last_element_store_preserves_earlier_literal_slots() {
    check_scalar_images(
        "literal-update",
        b"function run(n) { const t = [7, 8, 9, n]; t[3] = n + 1; return t[0] + t[3]; }
          console.log(run(process.argv[2] ? 19 : 17));",
        b"local function run(n) local t = {7, 8, 9, n} t[4] = n + 1 return t[1] + t[4] end
          print(run(arg[1] and 19 or 17))",
        r#"(module
          (memory 1)
          (func (export "reduce") (param i32) (result i32)
            (local $n i32)
            (local.set $n (select (i32.const 19) (i32.const 17) (local.get 0)))
            (i32.store (i32.const 0) (i32.const 7))
            (i32.store (i32.const 4) (i32.const 8))
            (i32.store (i32.const 8) (i32.const 9))
            (i32.store (i32.const 12) (local.get $n))
            (i32.store (i32.const 12) (i32.add (local.get $n) (i32.const 1)))
            (i32.add (i32.load (i32.const 0)) (i32.load (i32.const 12)))))"#,
        &[(&[], "0", "25\n"), (&["run"], "1", "27\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn unused_module_parameter_keeps_the_exports_alias() {
    check_scalar_images(
        "unused-formal",
        include_bytes!("../../../quench-bench/primitives/cd/unused_formal.js"),
        include_bytes!("../../../quench-bench/primitives/cd/unused_formal.lua"),
        include_str!("../../../quench-bench/primitives/cd/unused_formal.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn normalized_key_reuses_the_property_name() {
    check_scalar_images(
        "prefix-key",
        include_bytes!("../../../quench-bench/primitives/cd/prefix_key.js"),
        include_bytes!("../../../quench-bench/primitives/cd/prefix_key.lua"),
        include_str!("../../../quench-bench/primitives/cd/prefix_key.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn literal_prefix_hit_removes_only_the_leading_match() {
    check_scalar_images(
        "prefix-hit",
        include_bytes!("../../../quench-bench/primitives/cd/prefix_hit.js"),
        include_bytes!("../../../quench-bench/primitives/cd/prefix_hit.lua"),
        include_str!("../../../quench-bench/primitives/cd/prefix_hit.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn literal_prefix_miss_preserves_the_module_name() {
    check_scalar_images(
        "prefix-miss",
        include_bytes!("../../../quench-bench/primitives/cd/prefix_miss.js"),
        include_bytes!("../../../quench-bench/primitives/cd/prefix_miss.lua"),
        include_str!("../../../quench-bench/primitives/cd/prefix_miss.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn cache_publication_surrounds_child_initialization() {
    check_scalar_images(
        "cache-publish",
        include_bytes!("../../../quench-bench/primitives/cd/cache_publish.js"),
        include_bytes!("../../../quench-bench/primitives/cd/cache_publish.lua"),
        include_str!("../../../quench-bench/primitives/cd/cache_publish.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn single_entry_read_precedes_cache_insert() {
    check_scalar_images(
        "cache-insert",
        include_bytes!("../../../quench-bench/primitives/cd/cache_insert.js"),
        include_bytes!("../../../quench-bench/primitives/cd/cache_insert.lua"),
        include_str!("../../../quench-bench/primitives/cd/cache_insert.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn private_record_membership_distinguishes_hit_and_miss() {
    check_scalar_images(
        "cache-membership",
        include_bytes!("../../../quench-bench/primitives/cd/cache_membership.js"),
        include_bytes!("../../../quench-bench/primitives/cd/cache_membership.lua"),
        include_str!("../../../quench-bench/primitives/cd/cache_membership.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn callee_initializes_empty_child_through_alias() {
    check_scalar_images(
        "init-child",
        include_bytes!("../../../quench-bench/primitives/cd/init_child.js"),
        include_bytes!("../../../quench-bench/primitives/cd/init_child.lua"),
        include_str!("../../../quench-bench/primitives/cd/init_child.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn callee_reads_field_of_private_child() {
    check_scalar_images(
        "call-nested-read",
        include_bytes!("../../../quench-bench/primitives/cd/call_nested_read.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_nested_read.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_nested_read.wat"),
        &[(&[], "0", "3\n"), (&["run"], "1", "5\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn callee_replaces_and_advances_private_child() {
    check_scalar_images(
        "call-replace-advance",
        include_bytes!("../../../quench-bench/primitives/cd/call_replace_advance.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_replace_advance.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_replace_advance.wat"),
        &[
            (&[], "0", "5\n"),
            (&["run"], "1", "7\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn callee_writes_child_before_advancing_counter() {
    check_scalar_images(
        "call-write-advance",
        include_bytes!("../../../quench-bench/primitives/cd/call_write_advance.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_write_advance.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_write_advance.wat"),
        &[
            (&[], "0", "5\n"),
            (&["run"], "1", "7\n"),
        ],
    );
    check_scalar_images(
        "call-copy-advance",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_advance.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_advance.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_advance.wat"),
        &[
            (&[], "0", "5\n"),
            (&["run"], "1", "7\n"),
        ],
    );
    check_scalar_images(
        "call-copy-append",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_append.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_append.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_append.wat"),
        &[
            (&[], "0", "5\n"),
            (&["run"], "1", "7\n"),
        ],
    );
    check_scalar_images(
        "call-copy-readback",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_readback.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_readback.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_readback.wat"),
        &[
            (&[], "0", "17\n"),
            (&["run"], "1", "17\n"),
        ],
    );
    check_scalar_images(
        "call-copy-computed",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_computed.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_computed.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_computed.wat"),
        &[
            (&[], "0", "20\n"),
            (&["run"], "1", "22\n"),
        ],
    );
    check_scalar_images(
        "call-copy-record",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_record.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_record.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_record.wat"),
        &[
            (&[], "0", "5\n"),
            (&["run"], "1", "7\n"),
        ],
    );
    check_scalar_images(
        "call-copy-assigned",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_assigned.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_assigned.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_assigned.wat"),
        &[
            (&[], "0", "5\n"),
            (&["run"], "1", "7\n"),
        ],
    );
    check_scalar_images(
        "call-copy-reused",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_reused.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_reused.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_reused.wat"),
        &[
            (&[], "0", "5\n"),
            (&["run"], "1", "7\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn final_private_write_seeds_the_next_call() {
    check_scalar_images(
        "call-counter-twice",
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_twice.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_twice.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_counter_twice.wat"),
        &[
            (&[], "0", "5\n"),
            (&["run"], "1", "7\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn coincident_numeric_edges_keep_the_counter_updates() {
    check_scalar_images(
        "call-counter-guard",
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_guard.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_guard.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_counter_guard.wat"),
        &[
            (&[], "0", "6\n"),
            (&["run"], "1", "8\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn repeated_growth_preserves_the_counter_across_allocator_calls() {
    check_scalar_images(
        "call-counter-grow",
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_grow.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_grow.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_counter_grow.wat"),
        &[
            (&[], "0", "6\n"),
            (&["run"], "1", "8\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn third_call_keeps_the_joined_private_counter() {
    check_scalar_images(
        "call-counter-three",
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_three.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_three.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_counter_three.wat"),
        &[
            (&[], "0", "7\n"),
            (&["run"], "1", "9\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn private_updates_share_spare_contexts_across_edges() {
    check_scalar_images(
        "call-counter-nine",
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_nine.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_nine.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_counter_nine.wat"),
        &[
            (&[], "0", "13\n"),
            (&["run"], "1", "15\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn conditional_allocation_resumes_the_private_update() {
    check_scalar_images(
        "call-counter-eight",
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_eight.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_counter_eight.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_counter_eight.wat"),
        &[
            (&[], "0", "12\n"),
            (&["run"], "1", "14\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn repeated_indexed_appends_preserve_the_counter() {
    check_scalar_images(
        "call-append-twice",
        include_bytes!("../../../quench-bench/primitives/cd/call_append_twice.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_append_twice.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_append_twice.wat"),
        &[
            (&[], "0", "6\n"),
            (&["run"], "1", "8\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn private_copy_preserves_the_last_record_argument() {
    check_scalar_images(
        "call-copy-one",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_one.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_one.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_one.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-copy-seed",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_seed.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_seed.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_seed.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-pair",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_pair.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_pair.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_pair.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-guard",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_guard.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_guard.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_guard.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-fields",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_fields.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_fields.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_fields.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-literal",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_literal.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_literal.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_literal.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-lookup",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_lookup.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_lookup.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_lookup.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-reader",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_reader.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_reader.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_reader.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-checked",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_checked.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_checked.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_checked.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-owner",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_owner.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_owner.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_owner.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-nested",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_nested.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_nested.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_nested.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-inside",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_inside.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_inside.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_inside.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-linked",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_linked.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_linked.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_linked.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-lazy",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_lazy.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_lazy.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_lazy.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-alternate",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_alternate.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_alternate.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_alternate.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-resize",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_resize.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_resize.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_resize.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-sweep",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_sweep.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_sweep.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_sweep.wat"),
        &[(&[], "0", "20\n"), (&["run"], "1", "22\n")],
    );
    check_scalar_images(
        "call-seed-latest",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_latest.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_latest.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_latest.wat"),
        &[(&[], "0", "22\n"), (&["run"], "1", "24\n")],
    );
    check_scalar_images(
        "call-seed-middle",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_middle.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_middle.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_middle.wat"),
        &[(&[], "0", "22\n"), (&["run"], "1", "24\n")],
    );
    check_scalar_images(
        "call-seed-interior",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_interior.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_interior.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_interior.wat"),
        &[(&[], "0", "22\n"), (&["run"], "1", "24\n")],
    );
    check_scalar_images(
        "call-seed-regrow",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_regrow.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_regrow.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_regrow.wat"),
        &[(&[], "0", "22\n"), (&["run"], "1", "24\n")],
    );
    check_scalar_images(
        "call-seed-regrow-checked",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_regrow_checked.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_regrow_checked.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_regrow_checked.wat"),
        &[(&[], "0", "22\n"), (&["run"], "1", "24\n")],
    );
    check_scalar_images(
        "call-seed-regrow-last",
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_regrow_last.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_seed_regrow_last.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_seed_regrow_last.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
    check_scalar_images(
        "lexical-capture",
        include_bytes!("../../../quench-bench/primitives/cd/lexical_capture.js"),
        include_bytes!("../../../quench-bench/primitives/cd/lexical_capture.lua"),
        include_str!("../../../quench-bench/primitives/cd/lexical_capture.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
    check_scalar_images(
        "global-choice",
        include_bytes!("../../../quench-bench/primitives/cd/global_choice.js"),
        include_bytes!("../../../quench-bench/primitives/cd/global_choice.lua"),
        include_str!("../../../quench-bench/primitives/cd/global_choice.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
    check_scalar_images(
        "parse-choice",
        include_bytes!("../../../quench-bench/primitives/cd/parse_choice.js"),
        include_bytes!("../../../quench-bench/primitives/cd/parse_choice.lua"),
        include_str!("../../../quench-bench/primitives/cd/parse_choice.wat"),
        &[(&[], "0", "24\n"), (&["run"], "1", "26\n")],
    );
    check_scalar_images(
        "call-copy-last",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_last.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_last.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_last.wat"),
        &[(&[], "0", "22\n"), (&["run"], "1", "24\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn repeated_private_copies_preserve_the_counter() {
    check_scalar_images(
        "call-copy-twice",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_twice.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_twice.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_twice.wat"),
        &[
            (&[], "0", "6\n"),
            (&["run"], "1", "8\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn callee_discards_unobserved_plain_indexed_accesses() {
    check_scalar_images(
        "call-unused-read",
        include_bytes!("../../../quench-bench/primitives/cd/call_unused_read.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_unused_read.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_unused_read.wat"),
        &[
            (&[], "0", "4\n"),
            (&["run"], "1", "6\n"),
        ],
    );
    check_scalar_images(
        "call-fill",
        include_bytes!("../../../quench-bench/primitives/cd/call_fill.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_fill.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_fill.wat"),
        &[
            (&[], "0", "4\n"),
            (&["run"], "1", "6\n"),
        ],
    );
    check_scalar_images(
        "call-copy",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy.wat"),
        &[
            (&[], "0", "4\n"),
            (&["run"], "1", "6\n"),
        ],
    );
    check_scalar_images(
        "call-copy-loop",
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_loop.js"),
        include_bytes!("../../../quench-bench/primitives/cd/call_copy_loop.lua"),
        include_str!("../../../quench-bench/primitives/cd/call_copy_loop.wat"),
        &[
            (&[], "0", "4\n"),
            (&["run"], "1", "6\n"),
        ],
    );
}

#[cfg(feature = "jit")]
#[test]
fn indexed_read_observes_the_published_copy() {
    check_scalar_images(
        "copy-factory-index",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_index.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_index.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_index.wat"),
        &[(&[], "0", "3\n"), (&["run"], "1", "5\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn constant_key_observes_the_first_copied_element() {
    check_scalar_images(
        "copy-factory-first",
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_first.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_factory_first.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_factory_first.wat"),
        &[(&[], "0", "1\n"), (&["run"], "1", "1\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn copied_buffer_survives_rebinding_at_the_dynamic_limit() {
    check_scalar_images(
        "copy-growth",
        include_bytes!("../../../quench-bench/primitives/cd/copy_growth.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_growth.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_growth.wat"),
        &[(&[], "0", "3\n"), (&["run"], "1", "5\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn covered_fill_flows_through_a_second_buffer() {
    check_scalar_images(
        "copy-fill",
        include_bytes!("../../../quench-bench/primitives/cd/copy_fill.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_fill.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_fill.wat"),
        &[(&[], "0", "1\n"), (&["run"], "1", "1\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn identity_fill_covers_first_index() {
    check_scalar_images(
        "first-fill",
        include_bytes!("../../../quench-bench/primitives/cd/first_fill.js"),
        include_bytes!("../../../quench-bench/primitives/cd/first_fill.lua"),
        include_str!("../../../quench-bench/primitives/cd/first_fill.wat"),
        &[(&[], "0", "1\n"), (&["run"], "1", "1\n")],
    );
}

#[cfg(feature = "jit")]
#[test]
fn indexed_transfer_preserves_dynamic_input() {
    check_scalar_images(
        "copy-cell",
        include_bytes!("../../../quench-bench/primitives/cd/copy_cell.js"),
        include_bytes!("../../../quench-bench/primitives/cd/copy_cell.lua"),
        include_str!("../../../quench-bench/primitives/cd/copy_cell.wat"),
        &[(&[], "0", "3\n"), (&["run"], "1", "5\n")],
    );
}

#[cfg(feature = "jit")]
fn check_scalar_images(
    name: &str,
    js: &[u8],
    lua: &[u8],
    wat: &str,
    cases: &[(&[&str], &str, &str)],
) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    let buffer = wast::parser::ParseBuffer::new(wat).unwrap();
    let mut module = wast::parser::parse::<wast::Wat<'_>>(&buffer).unwrap();
    let wasm = module.encode().unwrap();
    for (lang, source) in [("js", js), ("lua", lua), ("wasm", &wasm[..])] {
        let file = root.join("input").with_extension(lang);
        let image = root.join(format!("image-{lang}"));
        std::fs::write(&file, source).unwrap();
        let built = aot_compile::compile_experiment(&file, &image);
        assert!(built.status.success(), "{lang} {built:?}");
        for &(args, count, expected) in cases {
            let mut command = Command::new(&image);
            if lang == "wasm" {
                command.arg(count);
            } else {
                command.args(args);
            }
            let output = command.output().unwrap();
            assert!(output.status.success(), "{lang} {count} {output:?}");
            assert_eq!(output.stdout, expected.as_bytes(), "{lang} {count}");
        }
    }
}

#[cfg(feature = "jit")]
#[test]
fn canonical_product_images_preserve_signed_zero_and_overflow() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("canonical-products");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    for (name, expr, zero, product) in [
        ("negative-left", "-2 * x", "-Infinity", "-14"),
        ("negative-right", "x * -2", "-Infinity", "-14"),
        ("positive", "x * 2", "Infinity", "14"),
        ("wide", "x * 1073741824", "Infinity", "7516192768"),
    ] {
        let file = root.join(name).with_extension("js");
        let image = root.join(name);
        let source = format!(
            "function product(x) {{ return {expr}; }}
             const x = process.argv[2] ? 7 : 0;
             const y = product(x);
             console.log(x ? y : 1 / y);"
        );
        std::fs::write(&file, source).unwrap();
        let built = aot_compile::compile_experiment(&file, &image);
        assert!(built.status.success(), "{expr} {built:?}");
        for (args, expected) in [(&[][..], zero), (&["run"][..], product)] {
            let interpreted = invoke(&file, None, args);
            let compiled = Command::new(&image).args(args).output().unwrap();
            for output in [interpreted, compiled] {
                assert!(output.status.success(), "{expr} {output:?}");
                assert_eq!(output.stdout, format!("{expected}\n").as_bytes(), "{expr}");
            }
        }
    }
}

#[cfg(feature = "jit")]
#[test]
fn checked_capacity_survives_a_second_read_only_while_unchanged() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("checked-capacity");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    let lua = "local n=arg[1] and 1073741824 or 10
               local t={} t.n=n
               local r=1
               if t.n<1073741824 then r=2*t.n end
               print(r)";
    let js = "const n = process.argv[2] ? 1073741824 : 10;
              const t = {n};
              let r = 1;
              if (t.n < 1073741824) r = 2 * t.n;
              console.log(r);";
    let cases = [
        (
            "changed-capacity.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_capacity.lua")
                .replace("v.storage = b;", "b.n = 41; v.storage = b;"),
            ["41", "41"],
            false,
        ),
        (
            "capacity-and-element.js",
            include_str!("../../../quench-bench/primitives/cd/copy_capacity.js")
                .replace("console.log(v.storage.n)", "console.log(v.storage.n + b[n])"),
            ["9", "15"],
            false,
        ),
        (
            "different-capacity.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_capacity.lua")
                .replace("v.storage = b;", "v.storage = a;"),
            ["3", "5"],
            false,
        ),
        (
            "changed-copy.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_publish.lua")
                .replace("v.storage = b;", "b[n] = 91; v.storage = b;"),
            ["91", "91"],
            false,
        ),
        (
            "second-publication.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_publish.lua")
                .replace("v.storage = b;", "v.storage = b; v.storage = {};"),
            ["nil", "nil"],
            false,
        ),
        (
            "alias-after-publication.js",
            include_str!("../../../quench-bench/primitives/cd/copy_publish.js")
                .replace("v.storage = b;", "v.storage = b; b[n] = 17;"),
            ["17", "17"],
            false,
        ),
        (
            "direct-child.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_owner_bound.lua")
                .replace("v.storage[i]", "a[i]"),
            ["3", "5"],
            true,
        ),
        (
            "unused-owner.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_owner_bound.lua")
                .replace("v.storage[i]", "a[i]")
                .replace("v.storage.n", "n"),
            ["3", "5"],
            true,
        ),
        (
            "independent-child.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_owner_bound.lua")
                .replace("v.storage[i]", "a[i]")
                .replace("storage=a", "storage={n=1}"),
            ["nil", "nil"],
            false,
        ),
        (
            "changed-owner-bound.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_owner_bound.lua")
                .replace("local b =", "v.storage.n = n - 1; local b ="),
            ["nil", "nil"],
            false,
        ),
        (
            "independent-owner-bound.js",
            include_str!("../../../quench-bench/primitives/cd/copy_owner_bound.js")
                .replace("{n: n}", "{n: 8 - n}"),
            ["3", "undefined"],
            false,
        ),
        (
            "changed-owner.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_nested.lua")
                .replace("local b =", "v.storage = {}; local b ="),
            ["nil", "nil"],
            false,
        ),
        (
            "changed-child.js",
            include_str!("../../../quench-bench/primitives/cd/copy_nested.js")
                .replace("let b =", "v.storage[n] = 91; let b ="),
            ["91", "91"],
            false,
        ),
        (
            "changed-length.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_length.lua")
                .replace("local b =", "a.n = n - 1; local b ="),
            ["nil", "nil"],
            false,
        ),
        (
            "independent-length.js",
            include_str!("../../../quench-bench/primitives/cd/copy_length.js")
                .replace("{n: n}", "{n: 8 - n}"),
            ["3", "undefined"],
            false,
        ),
        (
            "strict-field.js",
            include_str!("../../../quench-bench/primitives/cd/copy_length.js")
                .replace("i <= a.n", "i < a.n"),
            ["undefined", "undefined"],
            false,
        ),
        (
            "different-key.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_length.lua")
                .replace("{n = n}", "{n = n, m = n - 1}")
                .replace("1, a.n", "1, a.m"),
            ["nil", "nil"],
            false,
        ),
        (
            "reassigned-limit.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_growth.lua")
                .replace("a = b", "a = b; n = n + 1"),
            ["nil", "nil"],
            false,
        ),
        (
            "exclusive-limit.js",
            include_str!("../../../quench-bench/primitives/cd/copy_growth.js")
                .replace("i <= n; i++) b", "i < n; i++) b"),
            ["undefined", "undefined"],
            false,
        ),
        (
            "reassigned-buffer.js",
            include_str!("../../../quench-bench/primitives/cd/copy_growth.js")
                .replace("a = b;", "a = b; a = {3: 17, 5: 19};"),
            ["17", "19"],
            false,
        ),
        (
            "mutated-source.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_growth.lua")
                .replace("local b =", "a[n] = 9; local b ="),
            ["9", "9"],
            false,
        ),
        (
            "copied-interior.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_fill.lua")
                .replace("b[1]", "b[3]"),
            ["3", "3"],
            true,
        ),
        (
            "short-producer.js",
            include_str!("../../../quench-bench/primitives/cd/copy_fill.js")
                .replacen("i <= n", "i < n", 1)
                .replace("b[1]", "b[3]"),
            ["undefined", "3"],
            false,
        ),
        (
            "changed-producer.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_fill.lua")
                .replace("i end", "i end; a[1] = 9;"),
            ["9", "9"],
            false,
        ),
        (
            "short-consumer.js",
            include_str!("../../../quench-bench/primitives/cd/copy_fill.js")
                .replace("i <= n; i++) b", "i <= 1; i++) b")
                .replace("b[1]", "b[2]"),
            ["undefined", "undefined"],
            false,
        ),
        (
            "uncovered-fill.lua",
            include_str!("../../../quench-bench/primitives/cd/first_fill.lua")
                .replace("print(b[1])", "print(b[4])"),
            ["nil", "4"],
            false,
        ),
        (
            "overwrite-fill.js",
            include_str!("../../../quench-bench/primitives/cd/first_fill.js")
                .replace("console.log", "b[1] = 9; console.log"),
            ["9", "9"],
            false,
        ),
        (
            "single-iteration.js",
            include_str!("../../../quench-bench/primitives/cd/first_fill.js")
                .replace("i <= n", "i <= 1"),
            ["1", "1"],
            true,
        ),
        (
            "zero-iteration.lua",
            include_str!("../../../quench-bench/primitives/cd/first_fill.lua")
                .replace("and 5", "and 0"),
            ["1", "nil"],
            false,
        ),
        (
            "interior-fill.js",
            include_str!("../../../quench-bench/primitives/cd/first_fill.js")
                .replace("b[1]", "b[3]"),
            ["3", "3"],
            true,
        ),
        (
            "reused-receiver.js",
            include_str!("../../../quench-bench/primitives/cd/copy_cell.js")
                .replace("const b = {n: 10};\na[n] = n;", "a[n] = n;\nconst b = {n: 10};"),
            ["3", "5"],
            true,
        ),
        (
            "reused-temporary.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_cell.lua")
                .replace("[n]", "[1]"),
            ["3", "5"],
            true,
        ),
        (
            "rebound-key.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_cell.lua")
                .replace("b[n] =", "n = n + 1; b[n] ="),
            ["nil", "nil"],
            false,
        ),
        (
            "changed-cell.js",
            include_str!("../../../quench-bench/primitives/cd/copy_cell.js")
                .replace("b[n] =", "a[n] = 17; b[n] ="),
            ["17", "17"],
            false,
        ),
        (
            "changed-source.lua",
            include_str!("../../../quench-bench/primitives/cd/copy_cell.lua")
                .replace("a[n] = n;", "a[n] = n; n = 7;")
                .replace("a[n]", "a[1]"),
            ["3", "5"],
            false,
        ),
        (
            "discarded-write.lua",
            include_str!("../../../quench-bench/primitives/cd/last_growth.lua")
                .replace("v.storage[n]", "v.storage[1]"),
            ["nil", "nil"],
            false,
        ),
        (
            "zero-visits.js",
            include_str!("../../../quench-bench/primitives/cd/last_growth.js")
                .replace("? 21 : 11", "? 21 : 0"),
            ["undefined", "21"],
            false,
        ),
        (
            "overwritten-index.lua",
            include_str!("../../../quench-bench/primitives/cd/last_growth.lua")
                .replace("print(v.storage", "v.storage[n] = 7\nprint(v.storage"),
            ["7", "7"],
            false,
        ),
        (
            "factory-mutates-counter.lua",
            include_str!("../../../quench-bench/primitives/cd/factory_growth.lua")
                .replace("local function allocate", "local v\nlocal function allocate")
                .replace("return {n = n}", "v.last_idx = 0 return {n = n}")
                .replace("local v = Vector.new()", "v = Vector.new()"),
            ["20", "20"],
            false,
        ),
        (
            "replacement-counter-write.lua",
            include_str!("../../../quench-bench/primitives/cd/counter_growth.lua")
                .replace("self.storage = {", "self.last_idx = 0 self.storage = {"),
            ["20", "20"],
            false,
        ),
        (
            "replacement-add.lua",
            include_str!("../../../quench-bench/primitives/cd/counter_growth.lua")
                .replace("2 * self.storage.n", "2 + self.storage.n"),
            ["12", "22"],
            true,
        ),
        ("limit.lua", lua.to_owned(), ["20", "1"], true),
        (
            "print.lua",
            lua.replace(
                "r=2*t.n end\n               print(r)",
                "print(2*t.n) else print(1) end",
            ),
            ["20", "1"],
            true,
        ),
        (
            "child-write.lua",
            lua.replace("local r=1", "local v={storage=t} local r=1")
                .replace(
                    "if t.n<1073741824 then r=2*t.n",
                    "if v.storage.n<1073741824 then t.n=1073741824 r=2*v.storage.n",
                ),
            ["2147483648", "1"],
            false,
        ),
        (
            "nullable-owner-literal-child.lua",
            "local a = {value = arg[1] and 9 or 3}
             local x = arg[1] and {child = a} or nil
             local n = 0
             if x ~= nil then n = x.child.value end
             print(n)".to_owned(),
            ["0", "9"],
            false,
        ),
        (
            "nullable-owner-assigned-child.lua",
            "local a = {}
             a.value = arg[1] and 9 or 3
             local x = arg[1] and {child = a} or nil
             local n = 0
             if x ~= nil then n = x.child.value end
             print(n)".to_owned(),
            ["0", "9"],
            false,
        ),
        (
            "nullable-root.lua",
            "local x = arg[1] and {child = {value = 9}} or nil
             local n = 0
             if x ~= nil and x.child ~= nil then n = x.child.value end
             print(n)".to_owned(),
            ["0", "9"],
            false,
        ),
        (
            "readback-overwrite.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_readback.lua")
                .replace("add(v,17)", "add(v,17); local t=v.storage; t[v.last-1]=29"),
            ["29", "29"],
            false,
        ),
        (
            "readback-early.js",
            include_str!("../../../quench-bench/primitives/cd/call_copy_readback.js")
                .replace("v.storage[v.last]=elem;", "if(v.last===4)return; v.storage[v.last]=elem;"),
            ["undefined", "17"],
            false,
        ),
        (
            "argument-write-skipped.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_reused.lua")
                .replace("v.last=v.last+1;", "if v.last>4 then v.last=31 end"),
            ["4", "31"],
            false,
        ),
        (
            "argument-write-rebound.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_reused.lua")
                .replace("v.last=v.last+1;", "v={last=42} v.last=v.last+1;"),
            ["4", "6"],
            false,
        ),
        (
            "argument-write-clobbered.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_reused.lua")
                .replace("print(v.last)", "local alias=v alias.last=42 print(v.last)"),
            ["42", "42"],
            false,
        ),
        (
            "counter-equality.js",
            include_str!("../../../quench-bench/primitives/cd/call_counter_guard.js")
                .replace("v.last > v.storage.n", "v.last == v.storage.n"),
            ["6", "8"],
            true,
        ),
        (
            "counter-inequality.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_guard.lua")
                .replace("v.last > v.storage.n", "v.last ~= v.storage.n"),
            ["6", "8"],
            true,
        ),
        (
            "growth-literal-capacity.js",
            include_str!("../../../quench-bench/primitives/cd/call_counter_grow.js")
                .replace("=alloc(10)", "={n:10}")
                .replace("log(v.last)", "log(v.storage.n)"),
            ["10", "10"],
            true,
        ),
        (
            "growth-literal-original.js",
            include_str!("../../../quench-bench/primitives/cd/call_counter_grow.js")
                .replace("=alloc(10)", "={n:10}")
                .replace("log(v.last)", "log(a.n)"),
            ["3", "5"],
            true,
        ),
        (
            "growth-capacity.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_grow.lua")
                .replace("print(v.last)", "print(v.storage.n)"),
            ["10", "10"],
            true,
        ),
        (
            "growth-original.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_grow.lua")
                .replace("print(v.last)", "print(a.n)"),
            ["3", "5"],
            true,
        ),
        (
            "third-original.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_three.lua")
                .replace("print(v.last)", "print(a.n)"),
            ["3", "5"],
            true,
        ),
        (
            "third-capacity.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_three.lua")
                .replace("print(v.last)", "print(v.storage.n)"),
            ["10", "10"],
            true,
        ),
        (
            "third-clobbered.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_three.lua")
                .replace("add(v,e);\nprint", "v.last=20 add(v,e);\nprint"),
            ["21", "21"],
            false,
        ),
        (
            "growth-side-effect.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_grow.lua")
                .replace("v.storage=alloc(10)", "v.storage=alloc(10) v.last=7"),
            ["9", "9"],
            false,
        ),
        (
            "counter-diverging.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_guard.lua")
                .replace("then\n\nend", "then v.last=v.last+10 end"),
            ["26", "28"],
            false,
        ),
        (
            "compare-hook.lua",
            "local n=0 local t=setmetatable({}, {__lt=function() n=n+1 return true end}) if t<t then end print(n)".to_owned(),
            ["1", "1"],
            false,
        ),
        (
            "compare-hook.js",
            "let n=0; const t={valueOf(){n++;return 2;}}; if(t<3){} console.log(n);".to_owned(),
            ["1", "1"],
            false,
        ),
        (
            "compare-getter.js",
            "let n=0; const t={get x(){n++;return 2;}}; if(t.x<3){} console.log(n);".to_owned(),
            ["1", "1"],
            false,
        ),
        (
            "counter-fresh.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_twice.lua")
                .replace("storage={},", ""),
            ["5", "7"],
            true,
        ),
        (
            "counter-alias.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_twice.lua")
                .replace("step(v);\nstep(v);", "step(v); local u=v u.last=40 step(v);"),
            ["41", "41"],
            false,
        ),
        (
            "counter-other.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_twice.lua")
                .replace("step(v);\nstep(v);", "step(v); local u={last=40} step(u);"),
            ["4", "6"],
            false,
        ),
        (
            "counter-skipped.lua",
            include_str!("../../../quench-bench/primitives/cd/call_counter_twice.lua")
                .replace("v.last=v.last+1;", "if v.last>3 then v.last=v.last+1 end"),
            ["3", "7"],
            false,
        ),
        (
            "versioned-storage.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_reused.lua")
                .replace("print(v.last)", "print(100*a.n + v.storage.n)"),
            ["306", "510"],
            false,
        ),
        (
            "reused-storage.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_reused.lua")
                .replace("local function alloc(n) local t={}", "local t={} local function alloc(n)")
                .replace("print(v.last)", "print(100*a.n + v.storage.n)"),
            ["606", "1010"],
            false,
        ),
        (
            "assigned-inherited-setter.js",
            "function make(n){let t={}; t.capacity=n; return t}
             const a=make(3);
             Object.defineProperty(Object.prototype,'capacity',{get(){return 37},set(x){}});
             const b=make(5);
             console.log(a.capacity+b.capacity);".to_owned(),
            ["40", "40"],
            false,
        ),
        (
            "assigned-conditional.js",
            "function make(n){let t={}; if(n)t.capacity=n; return t}
             const a=make(process.argv[2] ? 7 : 0);
             console.log(a.capacity || 11);".to_owned(),
            ["11", "7"],
            false,
        ),
        (
            "record-observed.js",
            include_str!("../../../quench-bench/primitives/cd/call_copy_record.js")
                .replace("console.log(v.last)", "console.log(v.storage[v.last-1]===e ? 1 : 0)"),
            ["1", "1"],
            false,
        ),
        (
            "record-alias.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_record.lua")
                .replace("print(v.last)", "e.x=29; print(v.storage[v.last-1].x)"),
            ["29", "29"],
            false,
        ),
        (
            "readback-clobbered.js",
            include_str!("../../../quench-bench/primitives/cd/call_copy_computed.js")
                .replace("const n =", "let n =")
                .replace("add(v,n+17);", "add(v,n+17); n=39;"),
            ["20", "22"],
            false,
        ),
        (
            "readback-modified.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_computed.lua")
                .replace("v.storage[v.last]=elem;", "elem=elem+4; v.storage[v.last]=elem;"),
            ["24", "26"],
            false,
        ),
        (
            "copy-append-read.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_append.lua")
                .replace("return v.last;", "return v.storage[v.last-1];"),
            ["17", "17"],
            false,
        ),
        (
            "copy-append-read.js",
            include_str!("../../../quench-bench/primitives/cd/call_copy_append.js")
                .replace("return v.last;", "return v.storage[v.last-1];"),
            ["17", "17"],
            false,
        ),
        (
            "copy-advance-alias.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_advance.lua")
                .replace("for i=1", "local alias=v; for i=1")
                .replace("b[i]=v.storage[i];", "b[i]=v.storage[i]; alias.last=31;"),
            ["32", "32"],
            false,
        ),
        (
            "copy-advance-branch.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_advance.lua")
                .replace("b[i]=v.storage[i];", "b[i]=v.storage[i]; if i==2 then v.last=42 end;"),
            ["43", "43"],
            false,
        ),
        (
            "observed-loop-copy.js",
            include_str!("../../../quench-bench/primitives/cd/call_copy_loop.js")
                .replace("let b =", "v.storage[v.storage.n]=31; let b =")
                .replace("return v.last;", "return v.storage[v.last-1];"),
            ["31", "31"],
            false,
        ),
        (
            "observed-loop-copy.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_loop.lua")
                .replace("local b =", "v.storage[v.storage.n]=31; local b =")
                .replace("return v.last;", "return v.storage[v.last-1];"),
            ["31", "31"],
            false,
        ),
        (
            "observed-copy.js",
            include_str!("../../../quench-bench/primitives/cd/call_copy.js")
                .replace("b[1]=", "v.storage[1]=31; b[1]=")
                .replace("return v.last;", "return v.storage[1];"),
            ["31", "31"],
            false,
        ),
        (
            "copy-live-temp.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy.lua")
                .replace("b[1]=v.storage[1];",
                    "local t=v.storage[1]; b[1]=t; v.last=t==nil and 19 or 20;"),
            ["19", "19"],
            false,
        ),
        (
            "length-fill.lua",
            include_str!("../../../quench-bench/primitives/cd/call_fill.lua")
                .replace("return v.last;", "return #v.storage;"),
            ["1", "1"],
            false,
        ),
        (
            "redirected-fill.lua",
            "local n=0
             local b=setmetatable({}, {__newindex=function(t,k,v) n=n+v end})
             b[1]=17
             print(n)".to_owned(),
            ["17", "17"],
            false,
        ),
        (
            "computed-fill.js",
            "let n=0;
             function value(){n++;return 17;}
             const b={};b[1]=value();console.log(n);".to_owned(),
            ["1", "1"],
            false,
        ),
        (
            "observed-fill.js",
            include_str!("../../../quench-bench/primitives/cd/call_fill.js")
                .replace("return v.last;", "return v.storage[1];"),
            ["17", "17"],
            false,
        ),
        (
            "observed-fill.lua",
            include_str!("../../../quench-bench/primitives/cd/call_fill.lua")
                .replace("return v.last;", "return v.storage[1];"),
            ["17", "17"],
            false,
        ),
        (
            "inherited-index.js",
            "let count=0;
             const a=Object.create({get 1(){count++;return 9;}});
             const t=a[1];
             console.log(count);".to_owned(),
            ["1", "1"],
            false,
        ),
        (
            "inherited-index.lua",
            "local count=0
             local a=setmetatable({}, {__index=function() count=count+1 return 9 end})
             local t=a[1]
             print(count)".to_owned(),
            ["1", "1"],
            false,
        ),
        (
            "used-index.lua",
            include_str!("../../../quench-bench/primitives/cd/call_unused_read.lua")
                .replace("v.storage = b;", "return t==nil and 19 or 20"),
            ["19", "19"],
            false,
        ),
        (
            "owner-reset.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_owner.js")
                .replace("ops.add(v,second);", "v.last_idx=1; ops.add(v,second);"),
            ["22", "24"],
            false,
        ),
        (
            "checked-capacity.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_checked.js")
                .replace("return null", "return second")
                .replace("ops.add(v,second);", "ops.add(v,second); a.n=5-n;"),
            ["20", "24"],
            false,
        ),
        (
            "checked-null.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_checked.js")
                .replace("return null", "return second")
                .replace("ops.add(v,second);", "ops.add(v,second); v.storage=null;"),
            ["22", "24"],
            false,
        ),
        (
            "checked-write.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_checked.js")
                .replace("return null", "return second")
                .replace("ops.add(v,second);", "ops.add(v,second); a[1]=second;"),
            ["22", "24"],
            false,
        ),
        (
            "sweep-empty.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_sweep.js")
                .replace("i<=v.storage.n", "i<v.storage.n")
                .replace("ops.at(v,1).x", "(ops.at(v,1)||second).x"),
            ["22", "24"],
            false,
        ),
        (
            "latest-overwrite.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_latest.js")
                .replace("ops.add(v,second);", "ops.add(v,second);v.storage[2]=first;"),
            ["20", "22"],
            false,
        ),
        (
            "installed-global.js",
            "console.log(typeof parseInt === 'undefined' ? 24 : 26);".to_owned(),
            ["26", "26"],
            false,
        ),
        (
            "parse-radix.js",
            "console.log(parseInt(process.argv[2] ? '1a!' : '18!', 16));".to_owned(),
            ["24", "26"],
            true,
        ),
        (
            "parse-overwrite.js",
            "if (process.argv[2]) parseInt = () => 26;
             console.log(parseInt('24', 10));".to_owned(),
            ["24", "26"],
            false,
        ),
        (
            "parse-coercion.js",
            "let n = 0;
             const radix = {valueOf() { ++n; return 10; }};
             console.log(parseInt('24', radix) + n);".to_owned(),
            ["25", "25"],
            false,
        ),
        (
            "inherited-global.js",
            "console.log(typeof toString === 'undefined' ? 24 : 26);".to_owned(),
            ["26", "26"],
            false,
        ),
        (
            "conditional-global.js",
            "if (process.argv[2]) globalThis.optionalSource = {};
             console.log(typeof optionalSource === 'undefined' ? 24 : 26);".to_owned(),
            ["24", "26"],
            false,
        ),
        (
            "lexical-before-store.js",
            "function lookup() { return [a, b]; }
             const a = {};
             let result = 0;
             try { lookup(); } catch (e) { result = 42; }
             const b = {};
             console.log(result);".to_owned(),
            ["42", "42"],
            false,
        ),
        (
            "regrow-wrong-input.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_regrow_last.js")
                .replace("2*v.storage.n", "2*v.first_idx")
                .replace("ops.at(v,3)", "(ops.at(v,3) || first)"),
            ["20", "22"],
            false,
        ),
        (
            "regrow-rebound.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_regrow_last.lua")
                .replace("ops.add(v,c);", "v.storage.n=1;ops.add(v,c);")
                .replace("ops.at(v,3)", "(ops.at(v,3) or first)"),
            ["20", "22"],
            false,
        ),
        (
            "regrow-above.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_regrow_checked.js")
                .replace("2*v.storage.n", "2")
                .replace("ops.at(v,2)", "(ops.at(v,3) || first)"),
            ["20", "22"],
            true,
        ),
        (
            "regrow-strict.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_regrow_checked.lua")
                .replace("2*v.storage.n", "2")
                .replace("i>v.storage.n", "i>=v.storage.n")
                .replace("ops.at(v,2)", "(ops.at(v,2) or first)"),
            ["20", "22"],
            true,
        ),
        (
            "regrow-flat.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_regrow.js")
                .replace("2*v.storage.n", "v.storage.n")
                .replace("v.storage[2].x", "(v.storage[2] || first).x"),
            ["20", "22"],
            false,
        ),
        (
            "regrow-mutated.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_regrow.lua")
                .replace("v.storage=a", "a.n=1;v.storage=a")
                .replace("v.storage[2].x", "(v.storage[2] or first).x"),
            ["20", "22"],
            false,
        ),
        (
            "interior-strict.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_interior.js")
                .replace("i<=v.storage.n", "i<v.storage.n")
                .replace("v.storage[2].x", "(v.storage[2] || first).x"),
            ["20", "22"],
            false,
        ),
        (
            "interior-stride.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_interior.lua")
                .replace("i=1,v.storage.n", "i=1,v.storage.n,2")
                .replace("v.storage[2].x", "(v.storage[2] or first).x"),
            ["20", "22"],
            false,
        ),
        (
            "middle-getter.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_middle.js")
                .replace("function alloc(n){let t={}; t.n=n; return t;}",
                         "let calls=0; function alloc(n){return {get n(){calls++;return n;}};}")
                .replace("console.log(v.storage[2].x);", "console.log(calls);"),
            ["3", "3"],
            false,
        ),
        (
            "middle-index.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_middle.lua")
                .replace("local function alloc(n) local t={} t.n=n return t end",
                         "local calls=0 local function alloc(n) return setmetatable({}, {__index=function() calls=calls+1 return n end}) end")
                .replace("print(v.storage[2].x)", "print(calls)"),
            ["3", "3"],
            false,
        ),
        (
            "middle-reset.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_middle.js")
                .replace("ops.add(v,c);", "v.last_idx=2;ops.add(v,c);"),
            ["24", "26"],
            false,
        ),
        (
            "middle-reset.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_middle.lua")
                .replace("ops.add(v,c);", "v.last_idx=2;ops.add(v,c);"),
            ["24", "26"],
            false,
        ),
        (
            "latest-overwrite.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_latest.lua")
                .replace("ops.add(v,second);", "ops.add(v,second);v.storage[2]=first;"),
            ["20", "22"],
            false,
        ),
        (
            "sweep-empty.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_sweep.lua")
                .replace("i=1,v.storage.n", "i=2,v.storage.n")
                .replace("ops.at(v,1).x", "(ops.at(v,1) or second).x"),
            ["22", "24"],
            false,
        ),
        (
            "resize-miss.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_resize.lua")
                .replace("a[1]=v.storage[1];", "a[1]=elem; a[2]=v.storage[1];"),
            ["22", "24"],
            false,
        ),
        (
            "resize-miss.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_resize.js")
                .replace("a[1]=v.storage[1];", "a[1]=elem; a[2]=v.storage[1];"),
            ["22", "24"],
            false,
        ),
        (
            "alternate-live.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_alternate.lua")
                .replace("ops.add(v,first);", "if n==5 then v.storage=alloc(0) end ops.add(v,first);")
                .replace("ops.at(v,1).x", "v.last_idx+n"),
            ["5", "6"],
            false,
        ),
        (
            "alternate-live.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_alternate.js")
                .replace("ops.add(v,first);", "if(n===5){v.storage=alloc(0);} ops.add(v,first);")
                .replace("ops.at(v,1).x", "v.last_idx+n"),
            ["5", "6"],
            false,
        ),
        (
            "lazy-inherit.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_lazy.lua")
                .replace("add=add,at=at", "add=add,at=at,storage=alloc(3)")
                .replace("ops.at(v,1).x", "v.storage.n+n+16"),
            ["22", "24"],
            false,
        ),
        (
            "lazy-shadow.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_lazy.js")
                .replace("add:add,at:at", "add:add,at:at,storage:alloc(3)")
                .replace("ops.at(v,1).x", "v.storage.n+n+7"),
            ["20", "22"],
            false,
        ),
        (
            "linked-early-read.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_linked.js")
                .replace("const ops=", "try{owner(10)}catch(e){first.x=second.x} const ops="),
            ["22", "24"],
            false,
        ),
        (
            "linked-shadow.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_linked.js")
                .replace("function owner(a){",
                    "function owner(a){const Object={setPrototypeOf(o,p){first.x=second.x;return o}};"),
            ["22", "24"],
            false,
        ),
        (
            "linked-delete.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_linked.js")
                .replace("add:add,at:at", "add:add,at:at,last_idx:1")
                .replace("ops.add(v,second);", "delete v.last_idx; ops.add(v,second);"),
            ["22", "24"],
            false,
        ),
        (
            "linked-delete.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_linked.lua")
                .replace("add=add,at=at", "add=add,at=at,last_idx=1")
                .replace("ops.add(v,second);", "v.last_idx=nil; ops.add(v,second);"),
            ["22", "24"],
            false,
        ),
        (
            "linked-newindex.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_linked.lua")
                .replace("{__index=ops}", "{__index=ops,__newindex=function() first.x=second.x end}")
                .replace("ops.add(v,second);", "ops.add(v,second); v.new=1;"),
            ["22", "24"],
            false,
        ),
        (
            "inside-effect.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_inside.lua")
                .replace("owner(a) return", "owner(a) first.x=second.x return"),
            ["22", "24"],
            false,
        ),
        (
            "inside-alternate.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_inside.lua")
                .replace("owner(a) return",
                    "owner(a) if arg[1] then return {storage=alloc(a),last_idx=1} end return")
                .replace("last_idx=1} end local v", "last_idx=2} end local v")
                .replace("ops.at(v,1)", "ops.at(v,2)"),
            ["20", "24"],
            false,
        ),
        (
            "nested-cursor.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_nested.lua")
                .replace("return t end", "return t, arg[1] and 1 or 2 end")
                .replace("function owner(a)", "function owner(a,k)")
                .replace("last_idx=1", "last_idx=k")
                .replace("ops.at(v,1)", "ops.at(v,2)"),
            ["20", "24"],
            false,
        ),
        (
            "nested-effect.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_nested.lua")
                .replace("local v=owner(alloc(10))",
                    "local function supply() first.x=second.x return alloc(10) end local v=owner(supply())"),
            ["22", "24"],
            false,
        ),
        (
            "owner-reset.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_owner.lua")
                .replace("ops.add(v,second);", "v.last_idx=1; ops.add(v,second);"),
            ["22", "24"],
            false,
        ),
        (
            "checked-capacity.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_checked.lua")
                .replace("return nil", "return second")
                .replace("ops.add(v,second);", "ops.add(v,second); a.n=5-n;"),
            ["20", "24"],
            false,
        ),
        (
            "checked-null.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_checked.lua")
                .replace("return nil", "return second")
                .replace("ops.add(v,second);", "ops.add(v,second); v.storage=nil;"),
            ["22", "24"],
            false,
        ),
        (
            "checked-write.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_checked.lua")
                .replace("return nil", "return second")
                .replace("ops.add(v,second);", "ops.add(v,second); a[1]=second;"),
            ["22", "24"],
            false,
        ),
        (
            "reader-different-key.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_reader.js")
                .replace("ops.at(v,1)", "ops.at(v,2)"),
            ["22", "24"],
            false,
        ),
        (
            "reader-write-in-reader.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_reader.js")
                .replace("return v.storage[i]", "v.storage[i]=second; return v.storage[i]"),
            ["22", "24"],
            false,
        ),
        (
            "reader-aliased-element.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_reader.js")
                .replace("ops.add(v,second);", "ops.add(v,second); a[1]=second;"),
            ["22", "24"],
            false,
        ),
        (
            "reader-runtime-key.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_reader.js")
                .replace("ops.at(v,1)", "ops.at(v,n===5?2:1)"),
            ["20", "24"],
            false,
        ),
        (
            "reader-different-key.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_reader.lua")
                .replace("ops.at(v,1)", "ops.at(v,2)"),
            ["22", "24"],
            false,
        ),
        (
            "reader-write-in-reader.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_reader.lua")
                .replace("return v.storage[i]", "v.storage[i]=second; return v.storage[i]"),
            ["22", "24"],
            false,
        ),
        (
            "reader-aliased-element.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_reader.lua")
                .replace("ops.add(v,second);", "ops.add(v,second); a[1]=second;"),
            ["22", "24"],
            false,
        ),
        (
            "reader-runtime-key.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_reader.lua")
                .replace("ops.at(v,1)", "ops.at(v,n==5 and 2 or 1)"),
            ["20", "24"],
            false,
        ),
        (
            "lookup-getter.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_lookup.js")
                .replace("const ops={add:add};", "const ops={get add(){v.last_idx=1; return add;}};"),
            ["22", "24"],
            false,
        ),
        (
            "lookup-index.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_lookup.lua")
                .replace("local ops={add=add};", "")
                .replace("ops.add(v,first);",
                    "local ops=setmetatable({}, {__index=function() v.last_idx=1; return add end}); ops.add(v,first);"),
            ["22", "24"],
            false,
        ),
        (
            "second-literal.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_literal.js")
                .replace("storage[1].x", "storage[2].x"),
            ["22", "24"],
            false,
        ),
        (
            "second-literal.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_literal.lua")
                .replace("storage[1].x", "storage[2].x"),
            ["22", "24"],
            false,
        ),
        (
            "overwritten-literal.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_literal.js")
                .replace("add(v,second);", "v.last_idx=1; add(v,second);"),
            ["22", "24"],
            false,
        ),
        (
            "overwritten-literal.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_literal.lua")
                .replace("add(v,second);", "v.last_idx=1; add(v,second);"),
            ["22", "24"],
            false,
        ),
        (
            "different-cursor.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_fields.js")
                .replace("first_idx:1", "first_idx:n+1")
                .replace("v.last_idx=v.last_idx+1", "v.first_idx=v.first_idx+1"),
            ["22", "24"],
            false,
        ),
        (
            "different-cursor.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_fields.lua")
                .replace("first_idx=1", "first_idx=n+1")
                .replace("v.last_idx=v.last_idx+1", "v.first_idx=v.first_idx+1"),
            ["22", "24"],
            false,
        ),
        (
            "conditional-replacement.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_guard.js")
                .replace("if (v.storage === null) {v.storage=alloc(10);}",
                    "if (v.last === 7) {v.storage=alloc(10); v.storage[v.last-1]=elem;}"),
            ["20", "24"],
            false,
        ),
        (
            "conditional-replacement.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_guard.lua")
                .replace("if v.storage == nil then v.storage=alloc(10) end",
                    "if v.last == 7 then v.storage=alloc(10); v.storage[v.last-1]=elem end"),
            ["20", "24"],
            false,
        ),
        (
            "overwrite-previous.js",
            include_str!("../../../quench-bench/primitives/cd/call_seed_pair.js")
                .replace("v.storage[v.last]=elem", "v.storage[v.last-1]=elem; v.storage[v.last]=elem"),
            ["22", "24"],
            false,
        ),
        (
            "overwrite-previous.lua",
            include_str!("../../../quench-bench/primitives/cd/call_seed_pair.lua")
                .replace("v.storage[v.last]=elem", "v.storage[v.last-1]=elem; v.storage[v.last]=elem"),
            ["22", "24"],
            false,
        ),
        (
            "changed-entry-index.js",
            include_str!("../../../quench-bench/primitives/cd/call_copy_seed.js")
                .replace("v.storage[v.last]=elem", "v.storage[v.last]={x:71}; v.last++; v.storage[v.last]=elem"),
            ["71", "71"],
            false,
        ),
        (
            "changed-entry-index.lua",
            include_str!("../../../quench-bench/primitives/cd/call_copy_seed.lua")
                .replace("v.storage[v.last]=elem", "v.storage[v.last]={x=71}; v.last=v.last+1; v.storage[v.last]=elem"),
            ["71", "71"],
            false,
        ),
        (
            "observed-copy-chain.js",
            "const a={},b={},c={};
             const k=process.argv[2]?2:1;
             a[k]=17; b[k]=a[k]; c[k]=b[k]; console.log(c[k]);".to_owned(),
            ["17", "17"],
            false,
        ),
        (
            "observed-copy-chain.lua",
            "local a,b,c={},{},{}
             local k=arg[1] and 2 or 1
             a[k]=17; b[k]=a[k]; c[k]=b[k]; print(c[k])".to_owned(),
            ["17", "17"],
            false,
        ),
        (
            "observed-repeated-append.js",
            include_str!("../../../quench-bench/primitives/cd/call_append_twice.js")
                .replace("console.log(v.last)", "console.log(v.storage[v.last-2].x)"),
            ["20", "22"],
            false,
        ),
        (
            "negative-index-alias.js",
            "const k=process.argv[2]?-3:7;
             const a={};
             const v={storage:a,last:k,count:0};
             function put(v,x){v.storage[v.last]=x; v.count=v.count+1;}
             put(v,11); put(v,17);
             console.log(a[\"-3\"]===17?17:29);".to_owned(),
            ["29", "17"],
            false,
        ),
        (
            "negative-named-store.js",
            "const k=process.argv[2]?-3:7;
             const a={};
             const v={storage:a};
             v.storage[\"-3\"]=17;
             console.log(a[k]===17?17:29);".to_owned(),
            ["29", "17"],
            false,
        ),
        (
            "numeric-named-alias.js",
            "const v={storage:{},last:process.argv[2]?0/0:4.5};
             v.storage[v.last]=17;
             console.log(v.storage.NaN===17?17:29);".to_owned(),
            ["29", "17"],
            false,
        ),
        (
            "invalid-numeric-key.lua",
            "local v={storage={},last=arg[1] and 0/0 or 4.5}
             local ok=pcall(function() v.storage[v.last]=17 end)
             print(ok and 17 or 29)".to_owned(),
            ["17", "29"],
            false,
        ),
        (
            "observed-child.js",
            include_str!("../../../quench-bench/primitives/cd/call_write_advance.js")
                .replace("return v.last;", "return v.storage[v.last-1];"),
            ["17", "17"],
            false,
        ),
        (
            "observed-child.lua",
            include_str!("../../../quench-bench/primitives/cd/call_write_advance.lua")
                .replace("return v.last;", "return v.storage[v.last-1];"),
            ["17", "17"],
            false,
        ),
        (
            "branch-overwrites-counter.lua",
            include_str!("../../../quench-bench/primitives/cd/call_write_advance.lua")
                .replace("v.last=v.last+1", "if v.last>4 then v.last=30 end v.last=v.last+1"),
            ["5", "31"],
            false,
        ),
        (
            "argument-alias.lua",
            include_str!("../../../quench-bench/primitives/cd/call_replace_advance.lua")
                .replace("if v.storage ==", "local alias=v alias.last=40 if v.storage =="),
            ["41", "41"],
            false,
        ),
        (
            "argument-second-call.lua",
            include_str!("../../../quench-bench/primitives/cd/call_replace_advance.lua")
                .replace("print(add", "add(v,17) print(add"),
            ["6", "8"],
            false,
        ),
        (
            "reuse-destination.lua",
            "local function grow(v,i)
                 if i>v.storage.n then v.storage.n=2*v.storage.n end
             end
             local s={n=10}
             local v={last=1,storage=s}
             for i=1,40 do grow(v,i) end
             print(v.storage.n)".to_owned(),
            ["40", "40"],
            true,
        ),
        (
            "replace-child.lua",
            "local function grow(v,i)
                 if i>v.storage.n then v.storage={n=2*v.storage.n} end
             end
             local s={n=10}
             local v={last=1,storage=s}
             for i=1,40 do grow(v,i) end
             print(v.storage.n)".to_owned(),
            ["40", "40"],
            true,
        ),
        ("limit.js", js.to_owned(), ["20", "1"], true),
        (
            "reversed.lua",
            lua.replace("t.n<1073741824", "1073741823>=t.n"),
            ["20", "1"],
            true,
        ),
        (
            "inclusive.lua",
            lua.replace("t.n<", "t.n<="),
            ["20", "2147483648"],
            false,
        ),
        (
            "mutation.lua",
            lua.replace("local r", "local u=t local r")
                .replace("then r=", "then u.n=1073741824 r="),
            ["2147483648", "1"],
            false,
        ),
    ];
    check_source_images(&root, cases);
}

#[cfg(feature = "jit")]
fn check_source_images(
    root: &Path,
    cases: impl IntoIterator<Item = (&'static str, String, [&'static str; 2], bool)>,
) {
    for (name, source, expected, required) in cases {
        let file = root.join(name);
        let image = root.join(format!("{name}.bin"));
        std::fs::write(&file, source).unwrap();
        let built = aot_compile::compile_experiment(&file, &image);
        // Optional cases may gain a proof later. Until then require explicit refusal.
        if !built.status.success() {
            assert!(
                !required && built.stderr.starts_with(b"refused:"),
                "{name} {built:?}"
            );
            assert!(!image.exists(), "{name} left an executable");
        }
        for (args, want) in [(&[][..], expected[0]), (&["run"][..], expected[1])] {
            let check = |out: Output| {
                assert!(out.status.success(), "{name} {out:?}");
                assert_eq!(out.stdout, format!("{want}\n").as_bytes(), "{name}");
            };
            check(invoke(&file, None, args));
            if built.status.success() {
                check(Command::new(&image).args(args).output().unwrap());
            }
        }
    }
}

#[cfg(feature = "jit")]
#[test]
fn nested_reads_preserve_counter_growth_with_or_without_parentheses() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nested-read-growth");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    let benchmark = include_str!("../../../quench-bench/primitives/cd/counter_growth.js");
    let split = benchmark.replace("this.storage.n", "(this.storage).n");
    for (name, source) in [("direct", benchmark.to_owned()), ("split", split)] {
        let file = root.join(format!("{name}.js"));
        let image = root.join(name);
        std::fs::write(&file, source).unwrap();
        let built = aot_compile::compile_experiment(&file, &image);
        assert!(built.status.success(), "{name} {built:?}");
        for (args, expected) in [(&[][..], "20\n"), (&["run"][..], "40\n")] {
            let output = Command::new(&image).args(args).output().unwrap();
            assert!(output.status.success(), "{name} {args:?} {output:?}");
            assert_eq!(output.stdout, expected.as_bytes(), "{name} {args:?}");
        }
    }
}

#[cfg(feature = "jit")]
#[test]
fn empty_counted_loop_can_be_its_own_header() {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("empty-counted-loop.lua");
    std::fs::write(
        &file,
        "local n = arg[1] and 20000 or 0\nfor i = 1, n do end\nprint(n)",
    )
    .unwrap();
    for mode in ["--no-jit", "--b-jit", "--u-jit"] {
        for (args, want) in [(&[][..], "0\n"), (&["run"][..], "20000\n")] {
            let output = Command::new(env!("CARGO_BIN_EXE_quench"))
                .arg(mode)
                .arg(&file)
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "{mode} {output:?}");
            assert_eq!(output.stdout, want.as_bytes(), "{mode}");
        }
    }
}
