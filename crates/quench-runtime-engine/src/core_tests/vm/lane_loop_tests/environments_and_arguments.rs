//! Lane loop tests: environments and arguments.

use super::*;

/// The program source of `lane_bodies_run_environment_activations`.
const LANE_BODIES_RUN_ENVIRONMENT_ACTIVATIONS_SOURCE: &str = r#"
      function counter(start) {
        let value = start;
        const bump = () => { value = value + 1; };
        const read = () => value;
        for (let i = 0; i < 200; i++) { bump(); value = value + 0; }
        return read() + value;
      }
      let total = 0;
      for (let calls = 0; calls < 3000; calls++) total = (total + counter(calls)) | 0;
      print(total);
    "#;

/// A lane body whose activation holds an environment runs it natively: its own locals
/// (`LoadEnvLocal`/`StoreEnvLocal`) and the closure over them (`MakeClosure`), which
/// materializes the environment the body then keeps reading and writing. The values are the
/// interpreter's, before and after the environment is made.
#[test]
fn lane_bodies_run_environment_activations() {
    let source = LANE_BODIES_RUN_ENVIRONMENT_ACTIVATIONS_SOURCE;
    assert_modes_agree(source, "lane-env-activation.js");
}

/// The `kept` text of `lane_bodies_read_their_arguments_binding`.
const LANE_BODIES_READ_THEIR_ARGUMENTS_BINDING_KEPT: &str = r#"
      function total(first) {
        let sum = 0;
        for (let i = 0; i < arguments.length; i = (i + 1) | 0) sum = (sum + arguments[i]) | 0;
        return (sum + first) | 0;
      }
      let t = 0;
      for (let calls = 0; calls < 3000; calls = (calls + 1) | 0) t = (t + total(calls, 1, 2, 3)) | 0;
      print(t);
    "#;

/// The `materialized` text of `lane_bodies_read_their_arguments_binding`.
const LANE_BODIES_READ_THEIR_ARGUMENTS_BINDING_MATERIALIZED: &str = r#"
      function gather(first) {
        const all = arguments;
        let sum = 0;
        for (let i = 0; i < all.length; i = (i + 1) | 0) sum = (sum + all[i]) | 0;
        return (sum + first) | 0;
      }
      let t = 0;
      for (let calls = 0; calls < 3000; calls = (calls + 1) | 0) t = (t + gather(calls, 4, 5)) | 0;
      print(t);
    "#;

/// A lane body reads its own `arguments`: the count and the kept values a keeping activation
/// holds, and the object's own data once a binding is materialized. The values are the
/// interpreter's in both cases.
#[test]
fn lane_bodies_read_their_arguments_binding() {
    let kept = LANE_BODIES_READ_THEIR_ARGUMENTS_BINDING_KEPT;
    let interpreted = printed(
        kept,
        "lane-arguments.js",
        quench_runtime::ExecutionMode::Interpreted,
        false,
    );
    assert_eq!(interpreted.len(), 1);
    assert_compiled_lane_prints_like_interpreter(kept, interpreted.clone());
    assert_eager_prints_like_interpreter(kept, interpreted.clone());
    // The binding is materialized before the loop reads it: the object's own data answers.
    let materialized = LANE_BODIES_READ_THEIR_ARGUMENTS_BINDING_MATERIALIZED;
    let interpreted = printed(
        materialized,
        "lane-arguments-object.js",
        quench_runtime::ExecutionMode::Interpreted,
        false,
    );
    assert_eq!(
        printed(
            materialized,
            "lane-arguments-object.js",
            quench_runtime::ExecutionMode::Compiled,
            true
        ),
        interpreted
    );
}

fn assert_compiled_lane_prints_like_interpreter(kept: &str, interpreted: Vec<String>) {
    assert_eq!(
        printed(
            kept,
            "lane-arguments.js",
            quench_runtime::ExecutionMode::Compiled,
            true
        ),
        interpreted
    );
}

fn assert_eager_prints_like_interpreter(kept: &str, interpreted: Vec<String>) {
    assert_eq!(
        printed(
            kept,
            "lane-arguments.js",
            quench_runtime::ExecutionMode::Compiled,
            false
        ),
        interpreted
    );
}

fn replace_length_source() -> &'static str {
    let source = r#"
      var inputs = ["abcabc", "xyz", "h\u00e9llo w\u00f6rld", "aaaa"];
      var total = 0;
      for (var i = 0; i < 3000; i++) {
        var s = inputs[i & 3];
        total = (total + s.replace(/a/g, "xy").length + s.replace(/zz/, "q").length
          + s.replace(/b/, "$&$&").length + s.replace(/l/g, "\u00e9\u00e9").length) | 0;
      }
      print(total);
    "#;
    source
}

/// The program source of `an_applied_keeping_activation_reads_its_kept_arguments`: lodash's
/// `overRest` shape, reduced.
const APPLIED_KEEPING_ACTIVATION_SOURCE: &str = r#"
      function call(value, func) { return func.apply(null, [value]); }
      function reader(leaf) {
        return function () { var args = arguments, length = args.length; leaf(); return typeof args[0]; };
      }
      var read = reader(function () {});
      var lost = 0;
      for (var n = 0; n < 30; n++) if (call({}, read) !== "object") lost++;
      print(lost);
    "#;

/// A body that reads its `arguments`, applied to more values than its parameters, keeps them after
/// its registers, where its reads address them; proving its captured leaf call leaves it its own view
/// (`inlined_views::keeps_own_view`), whose unit's registers would cover them. Every call reads the
/// value it was passed, under the interpreter (`--no-jit`) and the compiled modes alike.
#[test]
fn an_applied_keeping_activation_reads_its_kept_arguments() {
    let source = APPLIED_KEEPING_ACTIVATION_SOURCE;
    let name = "applied-keeping.js";
    let interpreted = printed(
        source,
        name,
        quench_runtime::ExecutionMode::Interpreted,
        false,
    );
    assert_eq!(interpreted, ["0"]);
    assert_modes_agree(source, name);
}

/// `String.prototype.replace(...).length` whose string nothing else reads takes the replacement's
/// length in the lane (`regexp_calls`): the interpreter's values over ASCII and non-ASCII
/// subjects, a literal and a `$` template, a match and none.
#[test]
fn a_replace_read_only_for_its_length_matches_the_interpreter() {
    let source = replace_length_source();
    assert_modes_agree(source, "replace-length.js");
}

/// A loop over a typed array runs as a b-jit region whose element and `length` rows read the typed view its entry
/// recorded (`LoopEntry::push_array`), one row per element kind; the stores convert as the interpreter's do (the clamp,
/// ToInt32, the binary32 rounding). Each loop carries two recurrences, which the interpreter's kernel would interpret
/// per iteration, so the loop is b-jit's and not the kernel's. The functions that index a typed parameter
/// have no body (it would leave at its first element), so nothing leaves.
#[test]
fn a_loop_over_a_typed_array_runs_as_a_base_region_that_never_leaves() {
    for kind in [
        "Float64Array",
        "Int32Array",
        "Uint8ClampedArray",
        "Float32Array",
        "Int8Array",
    ] {
        let source = format!(
            r#"(function () {{
          function fill(a) {{ let c = 0, d = 0; for (let i = 0; i < a.length; i++) {{ a[i] = i * 0.25 - 3; c = c ^ i; d = d | i; }} return c + d; }}
          function sum(a) {{ let s = 0, c = 0; for (let i = 0; i < a.length; i++) {{ s = s + a[i]; c = c ^ i; }} return s + c; }}
          const a = new {kind}(2000);
          let total = 0;
          for (let round = 0; round < 12; round++) {{ total = total + fill(a) + sum(a); }}
          globalThis.answer = total;
        }})();"#
        );
        let run = assert_tier_agrees(
            &source,
            Tier::BJit,
            Expect {
                completed: 0,
                leaves: 0,
            },
        );
        assert!(
            run.regions() > 0,
            "{kind}: the loops run as regions: {:?}",
            run.events
        );
        assert!(run.outcome.answer.is_some());
    }
}

/// Requires the interpreter, the compiled run with its lane body and the compiled run without it
/// to print the same answer, which must be one line.
fn assert_modes_agree(source: &str, name: &str) {
    let interpreted = printed(
        source,
        name,
        quench_runtime::ExecutionMode::Interpreted,
        false,
    );
    assert_eq!(interpreted.len(), 1);
    assert_eq!(
        printed(source, name, quench_runtime::ExecutionMode::Compiled, true),
        interpreted
    );
    assert_eq!(
        printed(source, name, quench_runtime::ExecutionMode::Compiled, false),
        interpreted
    );
}
