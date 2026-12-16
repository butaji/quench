//! Compare both live outputs of an i32 recurrence with scalar wrapping arithmetic.
extern crate quench_layers;

use quench_runtime::{ExecutionMode, Runtime, SystemHost};

fn run(relation: &str, delta: i32, step: i32, args: [i32; 3]) -> i32 {
    let source = format!(
        r#"(module
            (func (export "run") (param $i i32) (param $end i32) (param $sum i32) (result i32)
              (block $done
                (loop $next
                  (br_if $done (i32.{relation} (local.get $i) (local.get $end)))
                  (local.set $sum (i32.add (local.get $sum) (i32.const {delta})))
                  (local.set $i (i32.add (local.get $i) (i32.const {step})))
                  (br $next)))
              (i32.xor (local.get $sum) (local.get $i))))"#
    );
    let bytes = quench_wasm_test::text::encode(&source).unwrap();
    let function = quench_wasm::Engine::new()
        .compile_bytes(bytes.into(), quench_wasm::core_features())
        .unwrap()
        .lower_shared_i32("run")
        .unwrap();
    let mut runtime = Runtime::new(SystemHost);
    runtime.set_execution_mode(ExecutionMode::Interpreted);
    runtime.execute_wasm_i32(&function, &args).unwrap().unwrap()
}

#[test]
fn signed_edges_preserve_counter_and_wrapping_sum() {
    for (relation, inclusive) in [("gt_s", true), ("ge_s", false)] {
        for (args, delta) in [
            ([9, 2, 1], 1),
            ([7, 7, 42], 9),
            ([-5, 13, -7], -3),
            ([2, 400_000, 9], 7),
            ([2, 90, i32::MAX - 2], 3),
            ([2, 90, i32::MIN + 4], -2),
            ([1, 9, 0], 70_001),
            ([i32::MAX - 8, i32::MAX - 1, 17], 2),
        ] {
            let [mut i, end, mut sum] = args;
            while i < end || (inclusive && i == end) {
                sum = sum.wrapping_add(delta);
                i += 1;
            }
            assert_eq!(run(relation, delta, 1, args), sum ^ i, "{relation} {args:?}");
        }
    }
}

#[test]
fn unsigned_exits_and_nonunit_steps_keep_their_own_semantics() {
    assert_eq!(run("gt_u", 3, 1, [-2, 4, 7]), 7 ^ -2);
    assert_eq!(run("gt_s", 3, 2, [2, 10, 7]), 22 ^ 12);
}
