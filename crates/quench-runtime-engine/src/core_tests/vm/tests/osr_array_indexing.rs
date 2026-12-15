//! VM regressions: osr array indexing.

use super::*;
use crate::core_tests::vm::tests::function_named;

/// The index of the function named `name` in `program`.

#[test]
fn shared_osr_indexes_the_row_a_loop_reads_each_iteration() {
    // `a[e][f] = x` in a loop over `e` indexes the row `a[e]` the iteration read, not the
    // row the region entered with: the region declines an indexed register it defines
    // (sjcl's AES table setup, stanford-crypto-aes under `--jit`).
    let source = r#"
      function fill(v) {
        var a = [[], [], [], []], n;
        for (var f = 0; f < 300; f++) {
          n = v * f;
          for (var e = 0; 4 > e; e++) a[e][f] = n = n << 24 ^ n >>> 8;
        }
        var h = 0;
        for (var r = 0; r < 4; r++) for (var i = 0; i < 300; i++) h = (h * 31 + (a[r][i] | 0)) | 0;
        return h + ":" + a[0].length + ":" + a[3].length;
      }
      var out = [];
      for (var c = 0; c < 3; c++) out.push(fill(0x101));
      print(out.join(" "));
    "#;
    let program = Engine::specialize(source, "osr-row.js").unwrap();
    for policy in quench_runtime::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            ["1419804588:300:300 1419804588:300:300 1419804588:300:300"],
            "{policy:?}"
        );
    }
}

/// The program source of `shared_osr_indexes_arrays_that_field_reads_give`.
const SHARED_OSR_INDEXES_ARRAYS_THAT_FIELD_READS_GIVE_SOURCE: &str = r#"
      function B(n) { this.arr = []; for (var k = 0; k < n; k++) this.arr.push(k & 255); }
      B.prototype.mix = function mix(w, n) {
        var s = 0;
        for (var i = 0; i < n; i++) {
          var a = this.arr;
          var b = w.arr;
          s = (s + a[i] * 3 + b[i]) | 0;
          b[i] = (a[i] + i) & 1023;
        }
        return s;
      };
      var x = new B(3000), y = new B(3000), t = 0;
      for (var r = 0; r < 300; r++) t = (t + x.mix(y, 3000)) | 0;
      print(t + " " + y.arr[17] + " " + y.arr[2999]);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_indexes_arrays_that_field_reads_give() {
    // Each iteration reads the arrays from fields of `this` and of an argument, then reads
    // and stores their elements: the arrays are those the fields held at entry.
    let source = SHARED_OSR_INDEXES_ARRAYS_THAT_FIELD_READS_GIVE_SOURCE;
    let program = Engine::specialize(source, "osr-field-arrays.js").unwrap();
    let function_id = function_named(&program, "mix");
    for policy in quench_runtime::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();

        assert_eq!(
            compiled_output.borrow().as_slice(),
            ["804092460 34 110"],
            "{policy:?}"
        );
        let osr = main_osr(&compiled, function_id);
        // Loop sites are analyzed only where the JavaScript tiers run (`PolicyTiers::js_function_tiers`).
        let analyzes = quench_runtime::vm::tier_policy::tier_may_run(
            policy,
            quench_runtime::jit_mode::Tier::ANY,
        );
        assert_eq!(
            osr.admitted_sites,
            usize::from(analyzes),
            "field-array loop admission under {policy:?}"
        );
        let compiles = crate::compiled::loop_tier_compiles(policy);
        assert_eq!(
            osr.currently_compiled_sites,
            usize::from(compiles),
            "field-array loop native code under {policy:?}"
        );
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_indexes_from_negative_carried_roots() {
    // Loop-carried `i32`s below zero key reads at constant offsets from them (`r + 2`,
    // `++r`): their views hold them sign-extended, so a key folds its offset into the
    // access from the root's own 64 bits.
    let source = r#"
function walk(a, start, n) {
  var s = 0, r = start, q = start + n + 2;
  for (var i = 0; i < n; i++) {
    s += a[r + 2] + a[q - 1];
    s += a[++r + 1];
    q--;
  }
  return s;
}
var a = [];
for (var i = 0; i < 64; i++) a.push(i * 5 + 3);
var out = [];
for (var c = 0; c < 300; c++) out.push(walk(a, -2 + (c % 3), 40));
print(out.slice(290).join(" "));
"#;
    assert_compiled_matches_interpreted(source, "osr-negative-roots.js", None);
}
