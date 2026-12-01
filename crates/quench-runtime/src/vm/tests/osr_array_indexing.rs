//! VM regressions: osr array indexing.

use super::*;

/// The index of the function named `name` in `program`.
fn function_index_named(program: &crate::bytecode::ResidualProgram, name: &str) -> usize {
    program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap()
}

#[test]
fn shared_osr_int32_element_scans_keep_nested_loop_results() {
    // A nested loop reads arrays entry scanned to hold only `i32`s, without a tag guard
    // per read: a double, a hole past a grown length and a negative zero each fail the
    // scan, which widens the array's reads for the next compilation; results match Node.
    let source = r#"
function run(a, w, n) {
  var s = 0;
  for (var i = 0; i < n; i++) {
    for (var j = 0; j < a.length; j++) { s = (s + a[j] * (i + 1)) | 0; w[j] = (w[j] + a[j]) | 0; }
  }
  return s;
}
var out = [];
for (var k = 0; k < 400; k++) {
  var a = [], w = [];
  for (var j = 0; j < 30; j++) { a.push((j * 7 + k) | 0); w.push(j); }
  if (k == 300) a[5] = 2.5;
  if (k == 350) { a.length = 40; }
  if (k == 370) a[3] = -0;
  out.push(run(a, w, 20), w[7], w[29]);
}
var h = 0; for (var i = 0; i < out.length; i++) h = (h * 31 + (out[i] | 0) + (out[i] !== out[i] ? 7 : 0)) | 0;
print(h + " " + out.slice(-6).join(","));
    "#;
    let expected = ["-2093528250 3146850,8947,12049,3153150,8967,12069"];
    let program = Engine::specialize(source, "osr-int32-scan.js").unwrap();
    for mode in [None, Some(crate::ExecutionMode::Compiled)] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        if let Some(mode) = mode {
            vm.set_execution_mode(mode);
        }
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{mode:?}");
    }
}

/// The program source of `shared_osr_indexes_arrays_the_loop_loads`.
const SHARED_OSR_INDEXES_ARRAYS_THE_LOOP_LOADS_SOURCE: &str = r#"
function run(m, n) {
  var s = 0;
  for (var k = 0; k < n; k++) {
    var idx = k & 3;
    var row = m[idx];
    var j = (k >> 2) & 3;
    s = (s + row[j] * 3) | 0;
    row[(j + 1) & 3] = (row[j] + k) & 1023;
  }
  return s;
}
var out = [];
for (var r = 0; r < 300; r++) {
  var m = [];
  for (var i = 0; i < 4; i++) m.push([i, r & 7, 3, 4 + i, 5]);
  if (r == 200) delete m[1][2];
  if (r == 210) Object.freeze(m[2]);
  if (r == 220) m[3] = [9, 9, 9, 9, 9].slice();
  if (r == 230) m[0] = { 0: 1, 1: 2, 2: 3, 3: 4, 4: 5 };
  if (r == 240) Object.defineProperty(m[1], 3, { value: 7, writable: false });
  var v;
  try { v = run(m, 400); } catch (e) { v = "E" + e.constructor.name; }
  out.push(v + ":" + m[0][4] + "," + m[1][1] + "," + m[2][0] + "," + m[3][3]);
}
print(out.slice(-3).join(" ") + " | " + out[100] + " " + out[200] + " " + out[210] + " " + out[220] + " " + out[230] + " " + out[240]);
    "#;

#[test]
fn shared_osr_indexes_arrays_the_loop_loads() {
    // `row` is an array the loop reads from `m` each iteration: each access reads it from
    // its record (`LoopRegion::dynamic_arrays`). A hole, a frozen row, a copied row, a row
    // that is a plain object and one with an indexed descriptor each leave for the lane at
    // the access; results match Node.
    let source = SHARED_OSR_INDEXES_ARRAYS_THE_LOOP_LOADS_SOURCE;
    let expected = [
        "550356:5,290,546,248 550356:5,290,546,248 550356:5,290,546,248 | 550356:5,290,546,248 550356:5,290,546,248 417687:5,290,2,248 552156:5,290,546,254 550656:5,290,546,248 495609:5,773,546,248",
    ];
    let program = Engine::specialize(source, "osr-dynamic-arrays.js").unwrap();
    for mode in [None, Some(crate::ExecutionMode::Compiled)] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        if let Some(mode) = mode {
            vm.set_execution_mode(mode);
        }
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{mode:?}");
    }
}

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
    for policy in crate::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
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
    let function_id = function_index_named(&program, "mix");
    for policy in crate::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();

        assert_eq!(
            compiled_output.borrow().as_slice(),
            ["804092460 34 110"],
            "{policy:?}"
        );
        let osr = main_osr(&compiled, function_id);
        // Loop sites are analyzed only where the JavaScript tiers run (`PolicyTiers::js_function_tiers`).
        let analyzes = crate::vm::tier_policy::tier_may_run(policy, crate::jit_mode::Tier::ANY);
        assert_eq!(
            osr.admitted_sites,
            usize::from(analyzes),
            "field-array loop admission under {policy:?}"
        );
        let compiles = super::super::compiled::loop_tier_compiles(policy);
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
    let program = Engine::specialize(source, "osr-negative-roots.js").unwrap();
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    for policy in crate::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();
        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
    }
}
