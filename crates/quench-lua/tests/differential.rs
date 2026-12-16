//! Differential integration tests comparing `quench-lua` in every JIT mode byte-for-byte against `lua5.4`.

use std::process::{Command, Output};

const LUA_ORACLE: &str = "lua5.4";
const QUENCH_LUA: &str = env!("CARGO_BIN_EXE_quench-lua");

fn run_bin(bin: &str, args: &[&str]) -> Output {
    Command::new(bin)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to execute {bin}: {e}"))
}

/// Check the default invocation as well as every explicit mode against the same oracle.
fn assert_matches_lua(case_name: &str, script: &str) {
    // Lua rejects a separate -e argument beginning with '-' (including a
    // leading comment). Keep line numbers and pass identical source to both.
    let source = format!(" {script}");
    let script = source.as_str();
    let ref_out = run_bin(LUA_ORACLE, &["-e", script]);
    for flag in std::iter::once("default").chain(quench_runtime::jit_mode::flags()) {
        let args = [flag, "-e", script];
        let test_out = run_bin(QUENCH_LUA, &args[usize::from(flag == "default")..]);
        assert_eq!(
            ref_out.status.success(),
            test_out.status.success(),
            "[{case_name} {flag}] status mismatch\nref stderr: {}\ntest stderr: {}",
            String::from_utf8_lossy(&ref_out.stderr),
            String::from_utf8_lossy(&test_out.stderr),
        );
        assert_eq!(
            test_out.stdout,
            ref_out.stdout,
            "[{case_name} {flag}] stdout mismatch\nexpected:\n{}\ngot:\n{}",
            String::from_utf8_lossy(&ref_out.stdout),
            String::from_utf8_lossy(&test_out.stdout),
        );
    }
}

/// One `#[test]` per case: the case's name is its label and its script is `differential/<name>.lua`.
macro_rules! lua_cases {
    ($($name:ident),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_matches_lua(stringify!($name), include_str!(concat!("differential/", stringify!($name), ".lua")));
            }
        )*
    };
}

lua_cases! {
    ints_floats, bitwise_coercions, truthiness_logic, string_bytes, tables_raw,
    meta_access_call, meta_arith, meta_cmp_pairs, closures_loops, local_fn_upvalues, parameter_cells,
    varargs_multiret, ptc_100k, co_basic, co_pcall_ipairs, control_flow, const_and_close,
    library_members, record_storage, receiver_window, hot_return_arity, call_inputs,
    packed_close, nested_logical_tests, negated_comparison, loop_test_edges, repeat_close_order,
    string_format, string_patterns, table_lib, math_utf8, load_env_select, eval_order,
    goto_close, long_strings, for_in_close, pairs_next, xpcall_chain, co_running_status,
    method_calls, short_circuit, nan_div_rel, multi_level_upval, nested_breaks,
    nested_numeric_for, floor_modulo, nil_proto_newindex, multi_ret_iter, oob_inline_array,
    wave3_fixes, string_method_site_reread, proto_add_after_nil, plain_nil_store,
    string_meta_index, typed_table_keys, metatabled_nil_store, setmetatable_edges,
    metatable_hooks_rewritten_after_attach, load_literal_texts, error_location_command_line,
    hot_indexed_update, dense_growth, fresh_sequences, fresh_chunk_bindings, library_records,
    numeric_for, counter_domains, bounded_expressions, guarded_counter_limits,
    numeric_for_control_types, counted_edges, counted_add, constant_store_edges, counted_store_prefix,
    strided_edges, indexed_conditions, fallback_join, version_relations, assert_load_literal, library_exports,
    holder_to_polymorphic, own_to_inherited, lazy_own_reads, iterator_identity, lazy_global_iteration, replace_global_body,
    raw_replace_lazy_slot, delete_iteration_cursor, recursive_host_escape, store_protocol,
}

#[test]
fn diff_35_script_file_and_arg_table() {
    let tmp = std::env::temp_dir().join("quench_lua_diff_35.lua");
    std::fs::write(&tmp, "print(#arg, arg[1], arg[2], arg[3])\n").unwrap();
    let path = tmp.to_str().unwrap();
    let ref_out = run_bin(LUA_ORACLE, &[path, "alpha", "beta", "gamma"]);
    let test_out = run_bin(QUENCH_LUA, &["--no-jit", path, "alpha", "beta", "gamma"]);
    let _ = std::fs::remove_file(&tmp);
    assert!(ref_out.status.success() && test_out.status.success());
    assert_eq!(test_out.stdout, ref_out.stdout);
}
