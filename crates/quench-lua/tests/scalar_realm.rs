//! The optional bare projection is reserved for closed scalar Lua chunks.
use quench_lua::{compiler, stdlib::LuaHost};
use quench_runtime::{
    EntryRuntime, ExecutionMode, MemoryPolicy, NativeContext, RootedError, Teardown,
};
use std::cell::Cell;

thread_local! {
    static INITIALIZER_CALLS: Cell<usize> = const { Cell::new(0) };
}

fn test_initializer(_: &mut NativeContext<'_>) -> Result<(), RootedError> {
    INITIALIZER_CALLS.with(|calls| calls.set(calls.get() + 1));
    Err(RootedError::host("test scalar projection reached"))
}

fn run_chunk(source: &str, args: Vec<String>) -> Result<(), quench_runtime::JsError> {
    INITIALIZER_CALLS.with(|calls| calls.set(0));
    let program = compiler::compile_chunk(source.as_bytes(), "scalar_realm.lua").unwrap();
    EntryRuntime::run_projected_bare(
        LuaHost::new("scalar_realm.lua", args),
        program,
        ExecutionMode::Interpreted,
        MemoryPolicy::MemoryFirst,
        Teardown::Free,
        compiler::GLOBAL_ENV_NAME,
        test_initializer,
    )
}

fn assert_declines_projection(source: &str) {
    // Fallback execution can fail for host-dependent chunks; the initializer count is decisive.
    let _ = run_chunk(source, Vec::new());
    INITIALIZER_CALLS.with(|calls| assert_eq!(calls.get(), 0, "{source}"));
}

#[test]
fn tonumber_argument_loop_and_print_authorize_the_projection() {
    let source = r#"
        local limit = tonumber(arg[1]) or 0
        local total = 0
        for i = 1, limit do total = total + i end
        print(total)
    "#;
    assert!(run_chunk(source, vec!["5".to_owned()]).is_err());
    INITIALIZER_CALLS.with(|calls| assert_eq!(calls.get(), 1));
}

#[test]
fn multiplication_expression_authorizes_the_projection() {
    let source = "print((tonumber(arg[1]) or 3) * 2)";
    assert!(run_chunk(source, vec!["4".to_owned()]).is_err());
    INITIALIZER_CALLS.with(|calls| assert_eq!(calls.get(), 1));
}

#[test]
fn numeric_loop_backedge_join_authorizes_the_projection() {
    let source = r#"
        local value = 0
        for i = 1, 5 do
            if i == 3 then value = i else value = value + 1 end
        end
        print(value)
    "#;
    assert!(run_chunk(source, Vec::new()).is_err());
    INITIALIZER_CALLS.with(|calls| assert_eq!(calls.get(), 1));
}

#[test]
fn loop_backedge_widening_to_object_declines_projection() {
    let source = r#"
        local value = 0
        for i = 1, 5 do
            if i == 3 then value = {} end
        end
        print(type(value))
    "#;
    assert_declines_projection(source);
}

#[test]
fn malformed_chunk_preparation_fails_before_projection() {
    INITIALIZER_CALLS.with(|calls| calls.set(0));
    assert!(compiler::compile_chunk(b"local =", "scalar_realm.lua").is_err());
    INITIALIZER_CALLS.with(|calls| assert_eq!(calls.get(), 0));
}

#[test]
fn host_access_and_dynamic_shapes_decline_the_projection() {
    let cases = [
        "print(package.path)",
        "local g = _G; g.scalar_probe = 1; print(g.scalar_probe)",
        "tonumber = function(_) return 1 end; print(tonumber('x'))",
        "print(os.time())",
        "local n = arg[1]; if n then n = {} end; print(n)",
        "local chunk = load('return 1'); print(chunk())",
        "local s = ('abc'):sub(1, 1); print(s)",
    ];
    for source in cases {
        assert_declines_projection(source);
    }
}
