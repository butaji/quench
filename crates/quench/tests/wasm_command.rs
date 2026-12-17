//! A closed scalar export gets a process entry. Unsupported bindings must
//! refuse compilation, and a guest trap must skip the output continuation.
#![cfg(all(feature = "source", feature = "wasm", feature = "jit"))]
extern crate quench_layers;
use quench_runtime::vm::wasm::command::{Command as Guest, Process};
use quench_runtime::{ExecutionMode, Runtime, SystemHost, WasmInstance, WasmValue::I32};
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/aot_compile.rs"]
mod aot_compile;

fn compile(name: &str, source: &str, admitted: bool) -> PathBuf {
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wasm-command");
    std::fs::create_dir_all(&scratch).unwrap();
    let file = scratch.join(name).with_extension("wasm");
    let buffer = wast::parser::ParseBuffer::new(source).unwrap();
    let mut wat: wast::Wat<'_> = wast::parser::parse(&buffer).unwrap();
    std::fs::write(&file, wat.encode().unwrap()).unwrap();
    let image = file.with_extension("bin");
    if image.exists() {
        std::fs::remove_file(&image).unwrap();
    }
    let built = aot_compile::compile_experiment(&file, &image);
    assert_eq!(built.status.success(), admitted, "{name} {built:?}");
    assert_eq!(image.exists(), admitted);
    image
}

/// The same command staged over an interpreted instance and observed I/O.
struct Oracle<'a> {
    vm: &'a mut Runtime<SystemHost>,
    instance: &'a WasmInstance,
    index: u32,
    input: i32,
    output: Option<i32>,
}

impl Process for Oracle<'_> {
    type Int = i32;
    type Error = quench_runtime::JsError;

    fn argument(&mut self, index: u32) -> i32 {
        assert_eq!(index, 2);
        self.input
    }

    fn invoke(&mut self, input: i32) -> Result<i32, Self::Error> {
        let Some(I32(value)) = self
            .vm
            .invoke_wasm(self.instance, self.index, &[I32(input)])?
        else {
            panic!("wrong scalar result")
        };
        Ok(value)
    }

    fn line(&mut self, value: i32) {
        assert!(self.output.replace(value).is_none());
    }
}

fn check(image: &Path, input: i32, expected: Option<i32>) {
    let bytes = std::fs::read(image.with_extension("wasm")).unwrap();
    let module = quench_wasm::Engine::new()
        .compile(&bytes)
        .unwrap()
        .lower_shared_module_for(ExecutionMode::Interpreted)
        .unwrap();
    let mut vm = Runtime::new(SystemHost);
    vm.set_execution_mode(ExecutionMode::Interpreted);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    let command = Guest::bind(module).unwrap();
    let mut oracle = Oracle {
        vm: &mut vm,
        instance: &instance,
        index: command.index(),
        input,
        output: None,
    };
    assert_eq!(command.run(&mut oracle).is_ok(), expected.is_some());
    assert_eq!(oracle.output, expected);
    assert!(vm.release_wasm(instance));
    for mode in [ExecutionMode::Interpreted, ExecutionMode::Compiled] {
        vm.set_execution_mode(mode);
        match (command.invoke(&mut vm, input), expected) {
            (Ok(Some(I32(value))), Some(want)) => assert_eq!(value, want),
            (Err(_), None) => {}
            _ => panic!("isolated invocation disagrees for {input}"),
        }
    }

    let run = Command::new(image).arg(input.to_string()).output().unwrap();
    assert_eq!(
        run.status.code(),
        Some(i32::from(expected.is_none())),
        "{run:?}"
    );
    let text = expected.map(|n| format!("{n}\n")).unwrap_or_default();
    assert_eq!(run.stdout, text.as_bytes());
}

#[test]
fn only_immutable_literal_globals_need_no_instance_slot() {
    let image = compile(
        "literal-global",
        "(module (global i32 (i32.const -3))
            (func (export \"reduce\") (param i32) (result i32)
                local.get 0 global.get 0 i32.add))",
        true,
    );
    for n in [0_i32, -1, i32::MIN, i32::MAX] {
        check(&image, n, Some(n.wrapping_sub(3)));
    }
    for (name, declaration) in [
        ("mutable-global", "(global (mut i32) (i32.const -3))"),
        ("imported-global", "(import \"env\" \"value\" (global i32))"),
    ] {
        compile(
            name,
            &format!("(module {declaration}
                (func (export \"reduce\") (param i32) (result i32) global.get 0))"),
            false,
        );
    }
}

#[test]
fn private_memory_and_signed_result() {
    let image = compile(
        "private",
        include_str!("../../../quench-bench/primitives/cd/vector_untouched.wat"),
        true,
    );
    for n in [0_i32, 18000, 9, -9, i32::MIN, i32::MAX] {
        check(&image, n, Some(n.wrapping_add(1)));
    }
}

#[test]
fn bounded_copy_replays_loads_and_preserves_the_first_trap() {
    let source = include_str!("../../../quench-bench/primitives/cd/copy_fill.wat");
    let copy = compile("copy-fill", source, true);
    check(&copy, 0, Some(1));
    check(&copy, 1, Some(1));

    let last = source.replace("(i32.const 68)", "(i32.add (i32.const 64) (i32.mul (local.get $n) (i32.const 4)))");
    let selected = compile("copy-fill-last", &last, true);
    check(&selected, 0, Some(3));
    check(&selected, 1, Some(5));

    // The fourth load crosses the end of memory. The three-visit
    // path skips it and reads the zero-initialized high addresses.
    let bad = source.replace("(i32.load (i32.mul", "(i32.load offset=65520 (i32.mul");
    let trap = compile("copy-fill-load-trap", &bad, true);
    check(&trap, 0, Some(0));
    check(&trap, 1, None);
}

#[test]
fn traps_do_not_print_results() {
    let load = compile(
        "load",
        "(module (memory 1) (func (export \"get\") (param i32) (result i32) local.get 0 i32.load))",
        true,
    );
    check(&load, 65532, Some(0));
    check(&load, 65533, None);
    check(&load, -1, None);
    let div = compile(
        "div",
        "(module (func (export \"div\") (param i32) (result i32) i32.const 21 local.get 0 i32.div_s))",
        true,
    );
    check(&div, -3, Some(-7));
    check(&div, 0, None);
}

#[test]
fn open_or_unbounded_exports_are_refused() {
    compile(
        "import",
        "(module (import \"m\" \"f\" (func (param i32) (result i32))) (export \"f\" (func 0)))",
        false,
    );
    compile(
        "loop",
        "(module (func (export \"f\") (param i32) (result i32) loop br 0 end local.get 0))",
        false,
    );
    compile(
        "init",
        "(module (memory 1) (data (i32.const 0) \"a\") (func (export \"f\") (param i32) (result i32) local.get 0))",
        false,
    );
}

#[test]
fn countdown_preserves_zero_trips_traps_and_the_final_counter() {
    let source = r#"(module (memory 1)
        (func (export "reduce") (param $n i32) (result i32) (local $base i32)
            (block $done
                (loop $next
                    (br_if $done (i32.eqz (local.get $n)))
                    (i32.store (local.get $base)
                        (i32.sub (i32.load (local.get $base)) (i32.const 7)))
                    (local.set $n (i32.sub (local.get $n) (i32.const 1)))
                    (br $next)))
            (i32.add (local.get $n) (i32.load (i32.const 0)))))"#;
    let image = compile("countdown", source, true);
    for n in [0_i32, 1, 19, 18000] {
        check(&image, n, Some(n.wrapping_mul(-7)));
    }
    let bad = source
        .replace("(block $done", "(local.set $base (i32.const 65533)) (block $done");
    let trap = compile("countdown-trap", &bad, true);
    check(&trap, 0, Some(0));
    check(&trap, 1, None);
    for (name, variant) in [
        ("different-cell", source.replace("i32.store ", "i32.store offset=4 ")),
        ("varying-step", source.replace("(i32.const 7)", "(local.get $n)")),
        ("varying-address", source.replace("(local.get $base)", "(local.get $n)")),
        ("non-unit", source.replace("(i32.const 1)", "(i32.const 2)")),
    ] {
        compile(name, &variant, false);
    }
}

#[test]
fn countdown_through_a_bound_receiver_preserves_the_binding() {
    let source = r#"(module (memory 1)
        (func (export "reduce") (param $n i32) (result i32)
            (local $base i32) (local $alias i32)
            (local.set $base (i32.const 4))
            (block $done
                (loop $next
                    (br_if $done (i32.eqz (local.get $n)))
                    (local.set $alias (local.get $base))
                    (block
                        (i32.store (local.get $alias)
                            (i32.add (i32.load (local.get $alias)) (local.get $alias))))
                    (local.set $n (i32.sub (local.get $n) (i32.const 1)))
                    (br $next)))
            (i32.add (local.get $alias) (i32.load (i32.const 4)))))"#;
    let image = compile("bound-countdown", source, true);
    check(&image, 0, Some(0));
    check(&image, 9, Some(40));
    for (name, variant) in [
        ("bind-counter", source.replace("local.set $alias", "local.set $n")),
        ("changing-binding", source.replace("local.get $base", "local.get $n")),
        ("extra-effect", source.replace("(block\n", "(block (local.set $base (i32.const 8))\n")),
    ] {
        compile(name, &variant, false);
    }
}

#[test]
fn countdown_preserves_ordered_writes_disjoint_from_the_sum() {
    let source = r#"(module (memory 1)
        (func (export "reduce") (param $n i32) (result i32) (local $p i32)
            (block $done
                (loop $next
                    (br_if $done (i32.eqz (local.get $n)))
                    (i32.store offset=4 (local.get $p) (i32.const 3))
                    (i32.store offset=4 (local.get $p) (i32.const 7))
                    (i32.store (local.get $p)
                        (i32.add (i32.load (local.get $p)) (i32.const 2)))
                    (local.set $n (i32.sub (local.get $n) (i32.const 1)))
                    (br $next)))
            (i32.add (i32.load (i32.const 4)) (i32.load (i32.const 0)))))"#;
    let image = compile("ordered-writes", source, true);
    check(&image, 0, Some(0));
    check(&image, 9, Some(25));
    let trap = compile("write-trap", &source.replace("offset=4", "offset=65534"), true);
    check(&trap, 0, Some(0));
    check(&trap, 1, None);
    for (name, variant) in [
        ("partial-overlap", source.replace("offset=4", "offset=3")),
        ("varying-value", source.replace("(i32.const 7)", "(local.get $n)")),
        ("varying-base", source.replace("offset=4 (local.get $p)", "offset=4 (local.get $n)")),
    ] {
        compile(name, &variant, false);
    }
}

#[test]
fn isolated_byte_range_preserves_bounds_and_observers() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_size_index.wat");
    let image = compile("isolated-index", source, true);
    for n in [0, 1, 9, 18000, 65515] {
        check(&image, n, Some(n));
    }
    for n in [65516, -1, i32::MIN] {
        check(&image, n, None);
    }
    let bad = source.replace("const 12) (i32.const 1)", "const 12) (i32.const 65516)");
    let trap = compile("isolated-first", &bad, true);
    check(&trap, 0, Some(65515));
    check(&trap, 1, None);
    for (name, variant) in [
        ("index-second", source.replace("(call $size (local.get $v))", "(i32.load8_u (i32.const 22))")),
        ("index-overlap", source.replace("store8 offset=16", "store8 offset=11")),
        ("index-stride", source.replace("offset=8 (local.get $this)) (i32.const 1)", "offset=8 (local.get $this)) (i32.const 2)")),
        ("index-export", source.replace("(memory 1)", "(memory (export \"bytes\") 1)")),
    ] {
        compile(name, &variant, false);
    }
}

#[test]
fn byte_forwarding_requires_the_same_address_and_unsigned_width() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_size_readback.wat");
    let image = compile("readback", source, true);
    check(&image, 0, Some(0));
    check(&image, 18000, Some(18000));
    check(&image, 65516, None);
    let truncated = source.replace("(local.get $this)) (i32.const 1))", "(local.get $this)) (i32.const 257))");
    assert_ne!(truncated, source);
    check(&compile("low-byte", &truncated, true), 9, Some(9));
    compile("other-byte", &source.replace("load8_u offset=16", "load8_u offset=17"), false);
    compile("other-width", &source.replace("load8_u", "load16_u"), false);
}

#[test]
fn first_written_byte_is_observable_only_after_a_visit() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_first_write.wat");
    let image = compile("first-write", source, true);
    for n in [0, 1, 9, 18000, 65515] {
        check(&image, n, Some(if n == 0 { 0 } else { 7 }));
    }
    check(&image, 65516, None);
    let moved = source.replace("const 12) (i32.const 1)", "const 12) (i32.const 3)");
    compile("wrong-first", &moved, false);
    let moved = moved.replace("const 21)", "const 23)").replace("const 7)", "const 269)");
    check(&compile("moved-first", &moved, true), 9, Some(13));
}

#[test]
fn last_byte_requires_the_saved_count_and_unit_stride() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_bound_write.wat");
    let image = compile("bound-write", source, true);
    for n in [0, 1, 9, 18000, 65515] {
        check(&image, n, Some(if n == 0 { 0 } else { 7 }));
    }
    for n in [65516, -1] {
        check(&image, n, None);
    }
    let moved = source.replace("const 12) (i32.const 1)", "const 12) (i32.const 3)");
    let shifted = moved.replace("offset=20", "offset=22").replace("const 7)", "const 269)");
    check(&compile("bound-shift", &shifted, true), 9, Some(13));
    for (name, variant) in [
        ("bound-seed", moved),
        ("bound-base", source.replace("offset=20", "offset=19")),
        ("bound-stride", source.replace("offset=8 (local.get $this)) (i32.const 1)", "offset=8 (local.get $this)) (i32.const 2)")),
        ("bound-changed", source.replace("(block $done", "(local.set $n (i32.const 3)) (block $done")),
        ("bound-overwritten", source.replace("(i32.load8_u", "(local.set $limit (i32.const 0)) (i32.load8_u")),
    ] {
        assert_ne!(variant, source);
        compile(name, &variant, false);
    }
}

#[test]
fn indexed_payload_is_evaluated_at_the_observed_byte() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_key_write.wat");
    let last = compile("key-last", source, true);
    for n in [0, 1, 9, 255, 256, 257, 18000, 65515] {
        check(&last, n, Some(n & 255));
    }
    check(&last, 65516, None);
    let first = source.replace("offset=20 (local.get $limit)", "(i32.const 21)");
    check(&compile("key-first", &first, true), 9, Some(1));
    let moved = source.replace("const 12) (i32.const 1)", "const 12) (i32.const 3)")
        .replace("offset=20", "offset=22");
    check(&compile("key-shift", &moved, true), 9, Some(11));
    let other = source.replace(")) (i32.load offset=8 (local.get $this)))", ")) (i32.load offset=4 (local.get $this)))");
    assert_ne!(other, source);
    compile("key-other", &other, false);
}

#[test]
fn argument_payload_requires_aligned_counter() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_argument_write.wat");
    let last = compile("argument-last", source, true);
    for n in [0, 1, 9, 255, 256, 257, 18000, 65515] {
        check(&last, n, Some(n & 255));
    }
    check(&last, 65516, None);
    let first = source.replace("offset=20 (local.get $limit)", "(i32.const 21)");
    check(&compile("argument-first", &first, true), 9, Some(1));
    for (name, from, to) in [
        ("argument-offset", "(local.get $n)) (i32.const 1)", "(local.get $n)) (i32.const 2)"),
        ("argument-seed", "const 12) (i32.const 1)", "const 12) (i32.const 3)"),
        ("argument-limit", "local.set $limit (local.get $n)", "local.set $limit (i32.const 4)"),
    ] {
        let changed = source.replace(from, to);
        assert_ne!(changed, source);
        compile(name, &changed, false);
    }
}

#[test]
fn guarded_counter_limits_writes_but_preserves_the_observation() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_capacity_write.wat");
    let image = compile("guarded-counter", source, true);
    for n in [0, 1, 255, 256, 17999, 18000, 18001, 65515] {
        check(&image, n, Some(if n <= 18000 { n & 255 } else { 0 }));
    }
    check(&image, 65516, None);
    let first = source.replace("offset=20 (local.get $limit)", "(i32.const 21)");
    check(&compile("guarded-first", &first, true), 18001, Some(1));
    let empty = first.replace("i32.const 18000", "i32.const 0");
    check(&compile("guarded-empty", &empty, true), 9, Some(0));
    let wrong = source.replace("i32.gt_u", "i32.lt_u");
    compile("guarded-reversed", &wrong, false);
}

#[test]
fn guarded_index_must_read_the_updated_cell() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_index_guard.wat");
    let image = compile("index-guard", source, true);
    for n in [0, 1, 255, 256, 17999, 18000, 18001, 65515] {
        check(&image, n, Some(if n <= 18000 { n & 255 } else { 0 }));
    }
    check(&image, 65516, None);
    let empty = source.replace("i32.const 18000", "i32.const 0");
    check(&compile("index-guard-zero", &empty, true), 1, Some(0));
    let other = source.replace("i32.gt_u (i32.load offset=8", "i32.gt_u (i32.load offset=4");
    assert_ne!(source, other);
    compile("index-guard-other-cell", &other, false);
}

#[test]
fn nested_guard_requires_an_invariant_word() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_nested_guard.wat");
    let image = compile("nested-guard", source, true);
    for n in [0, 1, 255, 256, 17999, 18000, 18001, 65515] {
        check(&image, n, Some(if n <= 18000 { n & 255 } else { 0 }));
    }
    check(&image, 65516, None);
    let short = source.replace("i32.const 18000", "i32.const 7");
    let short_image = compile("nested-short", &short, true);
    check(&short_image, 7, Some(7));
    check(&short_image, 8, Some(0));
    for (name, offset) in [("index", 8), ("overlap", 7), ("bytes", 16), ("outside", 65536)] {
        let changed = source.replace("(i32.load (local.get $this))",
            &format!("(i32.load offset={offset} (local.get $this))"));
        assert_ne!(source, changed);
        compile(&format!("nested-{name}"), &changed, false);
    }
}

#[test]
fn presence_guard_requires_a_proven_nonzero_receiver() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_dual_guard.wat");
    let guard = "(if (i32.eqz (local.get $this)) (then (return)))";
    assert!(source.contains(guard));
    let repeated = source.replace(guard, &format!("{guard}\n    {guard}"));
    for (name, code) in [("dual", source), ("repeated", repeated.as_str())] {
        let image = compile(name, code, true);
        for n in [0, 1, 18000, 18001, 65515] {
            check(&image, n, Some(if n <= 18000 { n & 255 } else { 0 }));
        }
        check(&image, 65516, None);
    }
    let variable = source.replace(guard, &guard.replace("$this", "$elem"));
    compile("variable-presence", &variable, false);
    let zero = source.replace("(i32.const 4)", "(i32.const 0)")
        .replace("(i32.const 8)", "(i32.const 4)")
        .replace("(i32.const 12)", "(i32.const 8)")
        .replace("offset=20", "offset=16");
    compile("missing-receiver", &zero, false);
}

#[test]
fn cold_initialization_skips_only_the_unselected_arm() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_cold_alloc.wat");
    let init = "(local.set $this (call $new))";
    assert!(source.contains(init));
    let nested = source.replace(init,
        &format!("(if (local.get $elem) (then {init}) (else (unreachable)))"));
    for (name, code) in [("cold-init", source), ("cold-nested", nested.as_str())] {
        let image = compile(name, code, true);
        for n in [0, 1, 18000, 18001, 65515] {
            check(&image, n, Some(if n <= 18000 { n & 255 } else { 0 }));
        }
        check(&image, 65516, None);
    }
    let live = source.replace(&format!("(then {init})"), &format!("(then {init}) (else (return))"));
    assert_ne!(live, source);
    compile("live-else", &live, false);
    let variable = source.replace("i32.eqz (local.get $this)", "i32.eqz (local.get $elem)");
    compile("variable-init", &variable, false);
}

#[test]
fn loop_alloc_preserves_zero_positive_and_trap_behavior() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_loop_alloc.wat");
    let image = compile("loop-alloc", source, true);
    check(&image, 0, Some(0));
    for n in [1, 9, 18000] { check(&image, n, Some(7)); }
    let oob = source.replace("(i32.store (i32.const 32) (i32.const 7))", "(i32.store (i32.const 65536) (i32.const 7))");
    let trap = compile("loop-alloc-oob", &oob, true);
    check(&trap, 0, Some(0));
    check(&trap, 1, None);
    let varying = source.replace("(call $initialize (local.get $v))", "(call $initialize (local.get $n))");
    compile("loop-alloc-varying", &varying, false);
}

#[test]
fn guarded_prefix_must_be_independent_of_the_sum() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_size_alloc.wat");
    let image = compile("guarded-prefix", source, true);
    for n in [0, 1, 9, 18000] { check(&image, n, Some(n)); }
    let trap = source.replace("offset=12", "offset=65536");
    let image = compile("guarded-prefix-trap", &trap, true);
    check(&image, 0, Some(0));
    check(&image, 1, None);
    for (name, changed) in [
        ("overlap", source.replace("offset=12", "offset=11")),
        ("guard", source.replace("i32.load (local.get $this)", "i32.load offset=8 (local.get $this)")),
        ("value", source.replace("(i32.const 7)", "(i32.load offset=8 (local.get $this))")),
    ] {
        assert_ne!(changed, source);
        compile(&format!("guarded-prefix-{name}"), &changed, false);
    }
}

#[test]
fn inclusive_word_ceiling_limits_only_successful_visits() {
    let source = include_str!("../../../quench-bench/primitives/cd/vector_size_limit.wat");
    let image = compile("size-limit", source, true);
    for n in [0, 1, 17999, 18000, 18001] {
        check(&image, n, Some(n.min(18000)));
    }
    let read = "(i32.load (local.get $this))";
    let trap = compile("size-limit-trap", &source.replace(read, "(i32.load offset=65536 (local.get $this))"), true);
    check(&trap, 0, Some(0));
    check(&trap, 1, None);
    let seed = source.replace("(i32.const 12) (i32.const 1)", "(i32.const 12) (i32.const -2)");
    let past = compile("size-limit-past", &seed, true);
    check(&past, 4, Some(-3));
    let wrap = compile("size-limit-wrap", &seed.replace(read, "(i32.const -1)"), true);
    check(&wrap, 4, Some(1));
    for (name, changed) in [
        ("alias", source.replace(read, "(i32.load offset=7 (local.get $this))")),
        ("stride", source.replace("(i32.const 1))))", "(i32.const 2))))")),
    ] {
        assert_ne!(changed, source);
        compile(&format!("size-limit-{name}"), &changed, false);
    }
}

#[test]
fn unit_limit_preserves_entry_test_and_requires_progress() {
    let source = r#"(module (func (export "f") (param $x i32) (result i32) (local $i i32)
        (local.set $i (i32.const 4))
        (block $done (loop $again
            (br_if $done (i32.ge_u (local.get $i) (local.get $x)))
            (local.set $i (i32.add (local.get $i) (i32.const 1)))
            (br $again)))
        (local.get $i)))"#;
    let up = compile("unit-up", source, true);
    let descending = source.replace("ge_u", "le_s").replace("i32.add", "i32.sub");
    let down = compile("unit-down", &descending, true);
    for x in [0, 3, 4, 9] {
        check(&up, x, Some(x.max(4)));
        check(&down, x, Some(x.min(4)));
    }
    check(&down, -9, Some(-9));
    let large = Command::new(up).arg("-1").output().unwrap();
    assert!(large.status.success());
    assert_eq!(large.stdout, b"-1\n");
    for (name, from, to) in [
        ("unit-away", "ge_u", "le_u"),
        ("unit-wrap", "ge_u", "gt_u"),
        ("unit-skip", "const 1", "const 2"),
        ("unit-changing", "local.set $i (i32.add", "local.set $x (i32.add"),
    ] {
        compile(name, &source.replace(from, to), false);
    }
}

#[test]
fn repeated_guards_preserve_both_arms_and_require_a_stable_counter() {
    let source = r#"(module (func (export "f") (param $x i32) (result i32) (local $i i32)
        (local.set $i (i32.const 0))
        (block $done (loop $again
            (br_if $done (i32.ge_u (local.get $i) (i32.const 5)))
            (if (i32.lt_s (local.get $x) (i32.const 3))
                (then (local.set $x (i32.add (local.get $x) (i32.const 2))))
                (else (local.set $x (i32.sub (local.get $x) (i32.const 1)))))
            (local.set $i (i32.add (local.get $i) (i32.const 1)))
            (br $again)))
        (local.get $x)))"#;
    let image = compile("guarded-both", source, true);
    for x in [-9, 0, 2, 3, 10] {
        let expected = (0..5).fold(x, |v, _| if v < 3 { v + 2 } else { v - 1 });
        check(&image, x, Some(expected));
    }
    for (name, variant) in [
        (
            "guarded-latch",
            source.replace("then (local.set $x", "then (local.set $i"),
        ),
        (
            "guarded-escape",
            source.replace("(then ", "(then (br $done) "),
        ),
        (
            "guarded-huge",
            source.replace("i32.const 5", "i32.const 50000"),
        ),
    ] {
        compile(name, &variant, false);
    }
}

#[test]
fn bounded_result_blocks_preserve_operands_and_reject_hidden_counter_writes() {
    let source = r#"(module (func (export "f") (param $x i32) (result i32) (local $i i32)
        (local.set $i (i32.const 0))
        (block $done (loop $again
            (br_if $done (i32.ge_u (local.get $i) (i32.const 4)))
            (local.set $x (i32.add (local.get $x)
                (block (result i32) (block (result i32) (local.get $i)))))
            (local.set $i (i32.add (local.get $i) (i32.const 1)))
            (br $again)))
        (local.get $x)))"#;
    let image = compile("bounded-result", source, true);
    for x in [0i32, -7, i32::MAX] {
        check(&image, x, Some(x.wrapping_add(6)));
    }
    let write = source.replace("(block (result i32) (local.get $i))",
        "(block (result i32) (local.tee $i (local.get $x)))");
    compile("bounded-result-counter", &write, false);
}

#[test]
fn identity_calls_keep_argument_traps_and_neighboring_leaf_locals() {
    let source = r#"(module
        (func $id (param i32) (result i32) local.get 0)
        (func $plus (param i32) (result i32) local.get 0 i32.const 3 i32.add)
        (func (export "run") (param i32) (result i32)
            (call $plus (call $id (call $id (i32.div_s (i32.const 21) (local.get 0)))))))"#;
    let image = compile("identity-argument", source, true);
    check(&image, 0, None);
    check(&image, 3, Some(10));
    check(&image, -7, Some(0));
    let constant = source.replacen("local.get 0)", "i32.const 5)", 1);
    let image = compile("not-identity", &constant, true);
    check(&image, 3, Some(8));
}

#[test]
fn bounded_stores_preserve_readback_and_conditional_traps() {
    let source = include_str!("../../../quench-bench/primitives/cd/index_growth.wat");
    let read = source.replace("    (local.get $capacity)))", "    (i32.load (i32.const 84))))");
    assert_ne!(read, source);
    let image = compile("bounded-store-read", &read, true);
    check(&image, 0, Some(0));
    check(&image, 1, Some(21));
    let trap = source.replace("i32.store ", "i32.store offset=65456 ");
    let image = compile("bounded-store-trap", &trap, true);
    check(&image, 0, Some(20));
    check(&image, 1, None);
}

#[test]
fn private_table_calls_require_a_trap_free_immutable_target() {
    let source = r#"(module
        (type $sig (func (param i32) (result i32)))
        (memory 1)
        (table 2 funcref)
        (func $first (type $sig) local.get 0)
        (func $last (type $sig) local.get 0 i32.const 7 i32.add)
        (func $other)
        (elem (i32.const 0) $first $first)
        (elem (i32.const 1) $last)
        (func (export "reduce") (type $sig)
            local.get 0 i32.const 1 call_indirect (type $sig)))"#;
    let image = compile("private-overlap", source, true);
    check(&image, 12, Some(19));
    for (name, from, to) in [
        ("dynamic", "i32.const 1 call_indirect", "local.get 0 call_indirect"),
        ("null", "$first $first", "$first"),
        ("wrong-type", "1) $last", "1) $other"),
        ("outside", "i32.const 1 call_indirect", "i32.const 2 call_indirect"),
        ("bad-init", "0) $first $first", "1) $first $first"),
        ("exposed", "(table 2", "(table (export \"table\") 2"),
        ("mutation", "(func $other)", "(func $other i32.const 1 ref.null func table.set)"),
    ] {
        let mut case = source.replace(from, to);
        if name == "null" {
            case = case.replace("1) $last", "0) $last");
        }
        compile(&format!("private-{name}"), &case, false);
    }
}

#[test]
fn private_table_index_requires_one_invariant_argument() {
    let source = include_str!("../../../quench-bench/primitives/cd/dispatch_child.wat");
    let image = compile("private-argument", source, true);
    check(&image, 0, Some(24));
    check(&image, 1, Some(26));

    // A reusable instance also admits direct host entry to the helper.
    // Its index must still be checked even if the export supplies zero.
    let bytes = std::fs::read(image.with_extension("wasm")).unwrap();
    let module = quench_wasm::Engine::new()
        .compile(&bytes)
        .unwrap()
        .lower_shared_module_for(ExecutionMode::Interpreted)
        .unwrap();
    let mut vm = Runtime::new(SystemHost);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    assert!(vm.invoke_wasm(&instance, 1, &[I32(1), I32(24)]).is_err());
    assert!(vm.release_wasm(instance));

    let call = "(call $load (i32.const 0)";
    for (name, from, to) in [
        ("unknown", call, "(call $load (local.get $arg)"),
        ("outside", call, "(call $load (i32.const 1)"),
        ("null", "(elem (i32.const 0) $initialize)", ""),
        ("changed", "(call_indirect", "(local.set $key (i32.const 1)) (call_indirect"),
        ("alias", "(table 1 funcref)", "(table 1 funcref) (func (drop (call $load (i32.const 1) (i32.const 7))))"),
    ] {
        let other = source.replace(from, to);
        assert_ne!(other, source);
        compile(&format!("private-argument-{name}"), &other, false);
    }
}

#[test]
fn positional_forwarding_composes_without_erasing_work() {
    let source = include_str!("../../../quench-bench/primitives/cd/callback_cell.wat");
    let chain = source.replace(
        "(call $write (local.get $record))",
        "(call $next (local.get $record))) (func $next (param i32) (call $write (local.get 0))",
    );
    let image = compile("forward-chain", &chain, true);
    check(&image, 0, Some(24));
    check(&image, 1, Some(26));

    // Composing ordinary leaves must preserve effects and argument choice.
    for (name, body, expected) in [
        ("side-effect", "(call $write (local.get $record)) (i32.store (local.get $record) (i32.const 8))", 8),
        ("different-input", "(call $write (i32.const 4))", 0),
    ] {
        let changed = source.replace("(call $write (local.get $record))", body);
        let image = compile(&format!("forward-{name}"), &changed, true);
        check(&image, 0, Some(expected));
        check(&image, 1, Some(expected + 2));
    }
    let cycle = source.replace("(call $write (local.get $record))", "(call $visit (local.get $record))");
    compile("forward-cycle", &cycle, false);
}
