use super::audit::{is_compiler_symbol, is_interpreter_symbol, retained_execution_support};
use super::*;

#[test]
fn retention_report_includes_each_mechanism_once() {
    let symbols = "T quench_runtime::compile::ast::FunctionCompiler::first\n\
            T quench_runtime::compile::ast::FunctionCompiler::second\n\
            T oxc_parser::Parser::parse\n\
            T quench_runtime::vm::compiled::js_step_callout\n\
            T cranelift_native::builder\n\
            T core::option::Option<oxc_allocator::Allocator>::unwrap";
    let retained = retained_execution_support(symbols);
    assert_eq!(retained.len(), 4);
    assert!(retained["FunctionCompiler"].ends_with("::first"));
    assert!(retained.contains_key("oxc_parser::"));
    assert!(retained.contains_key("::js_step_callout"));
    assert!(retained.contains_key("cranelift_native"));
}

#[test]
fn interpreter_audit_preserves_native_frame_coordination_and_shared_validation() {
    for symbol in [
        "<quench_runtime::vm::Vm>::run_fast_lane",
        "quench_runtime::vm::dispatch_fast::derive_lane_view::<Host>",
        "quench_runtime::vm::compiled::js_step_callout::<Host>",
        "<quench_runtime::vm::Vm>::step_wasm",
        "<quench_runtime::vm::Vm>::js_tier_frame_entry",
    ] {
        assert!(is_interpreter_symbol(symbol), "{symbol}");
    }
    for symbol in [
        "<quench_runtime::vm::Vm>::run_general_loop::<false>",
        "<quench_runtime::vm::Vm>::step_operation_74",
        "quench_runtime::vm::dispatch_fast::fields_fit_in_lane",
    ] {
        assert!(!is_interpreter_symbol(symbol), "{symbol}");
    }
}

#[test]
fn compiler_audit_distinguishes_source_lowering_from_execution_analysis() {
    for symbol in [
        "quench_runtime::compile::Engine::specialize_host_script",
        "quench_runtime::compile::ast::FunctionCompiler::compile",
        "quench_runtime::compile::Engine::specialize_module_with_atom_prefix",
        "cranelift_native::target_isa_for",
        "0000000100000000 T <oxc_parser::Parser>::parse",
        "0000000100000000 T <oxc_semantic::SemanticBuilder as Trait>::build",
    ] {
        assert!(is_compiler_symbol(symbol), "{symbol}");
    }
    for symbol in [
        "quench_runtime::compile::liveness::register_roots",
        "quench_runtime::compile::regexp::validate_pattern_text",
        "quench_runtime::compile::program_profile::ProgramFootprint",
        "quench::specialize_host_script",
        "<core::ptr::drop_glue<alloc::vec::Vec<u64>>>",
        "_RAND_bytes",
    ] {
        assert!(!is_compiler_symbol(symbol), "{symbol}");
    }
}

#[test]
fn support_reports_reject_the_jit_and_the_full_sdk_bundle() {
    for (name, features) in [
        ("quench", vec!["native-execution", "bundled-sources"]),
        ("quench_runtime", vec!["native-execution", "jit"]),
        ("quench", vec!["native-execution", "aot"]),
    ] {
        let report = serde_json::json!({"reason": "compiler-artifact", "target": {"name": name}, "features": features}).to_string();
        let error = NativeSupport::from_cargo_report(&report, "quench", NativeImageSupport::Static)
            .err()
            .expect("unsupported SDK accepted");
        assert!(
            error.contains("native support")
                || error.contains("compiler dependency")
                || error.contains("architecture code generator"),
            "{error}"
        );
    }
}

#[test]
fn dynamic_source_support_requires_jit() {
    for (name, features, reason) in [
        ("quench", vec!["native-execution"], "no JIT"),
        ("quench_runtime", vec!["native-execution"], "no JIT"),
    ] {
        let report = serde_json::json!({"reason":"compiler-artifact","target":{"name":name},"features":features}).to_string();
        let error =
            NativeSupport::from_cargo_report(&report, "quench", NativeImageSupport::DynamicSource)
                .err()
                .expect("incompatible hybrid SDK accepted");
        assert!(error.contains(reason), "{name}: {error}");
    }
}

#[test]
fn unsuccessful_and_incomplete_support_build_reports_are_rejected() {
    assert!(
        NativeSupport::from_cargo_report(
            "{\"reason\":\"build-finished\",\"success\":false}",
            "quench",
            NativeImageSupport::Static
        )
        .err()
        .unwrap()
        .contains("successfully")
    );
    assert!(
        NativeSupport::from_cargo_report("", "quench", NativeImageSupport::Static)
            .err()
            .unwrap()
            .contains("incomplete")
    );
}

#[test]
fn support_report_keeps_the_reported_library_after_alias_replacement() {
    let root = std::env::temp_dir().join(format!("quench-sdk-artifact-{}", std::process::id()));
    let deps = root.join("deps");
    fs::create_dir_all(&deps).unwrap();
    let alias = root.join("libexample.rlib");
    let library = deps.join("libexample-selected.rlib");
    let metadata = deps.join("libexample-selected.rmeta");
    fs::write(&alias, b"different feature build").unwrap();
    fs::write(&library, b"selected feature build").unwrap();
    let files = vec![serde_json::json!(alias), serde_json::json!(metadata)];
    assert_eq!(
        exact_dependency(&alias, "example", &files).unwrap(),
        library
    );
    fs::remove_file(&library).unwrap();
    assert!(exact_dependency(&alias, "example", &files).is_err());
    fs::remove_dir_all(root).unwrap();
}
