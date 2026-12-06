use super::*;

const HOLES_SOURCE: &str = r#"
      function grow(n) {
        var a = [];
        for (var i = 0; i < n; i++) a[i] = i * 3;
        var h = [];
        h[n - 1] = 1;
        for (var j = n - 2; j >= 0; j--) h[j] = j & 7;
        var s = 0;
        for (var k = 0; k < n; k++) s = (s + a[k] + h[k]) | 0;
        return s + " " + a.length + " " + h.length;
      }
      var out;
      for (var c = 0; c < 200; c++) out = grow(2000);
      var seen = 0;
      Object.defineProperty(Array.prototype, 5, { set(v) { seen += v + 1; }, configurable: true });
      var late = grow(2000);
      delete Array.prototype[5];
      print(out + " | " + late + " " + seen);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_appends_and_fills_holes_in_place() {
    // The loops append at the length while the backing has room and fill holes below it.
    // Once a prototype holds an index, the entry declines, and the setter it defines runs.
    let source = HOLES_SOURCE;
    let program = Engine::specialize(source, "osr-append.js").unwrap();
    let function_id = function_named(&program, "grow");
    for policy in quench_runtime::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.program_state.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();

        assert_eq!(
            output.borrow().as_slice(),
            ["6003994 2000 2000 | 6003934 2000 2000 22"],
            "{policy:?}"
        );
        if !crate::compiled::loop_tier_compiles(policy) {
            continue;
        }
        let osr = main_osr(&compiled, function_id);
        assert!(
            osr.native_region_runs > 0,
            "no native run under {policy:?}: {osr:?}"
        );
        // A store leaves only where the backing is full, once per capacity growth.
        assert!(
            osr.exits < osr.native_region_runs,
            "appends left native code under {policy:?}: {osr:?}"
        );
    }
}

/// The program of the stencil wavefront test.
const WAVEFRONT_SOURCE: &str = r#"
      function bump(x) { x[0] = x[0] + 1; }
      function sweep(x, x0, a, c, width, height, rowSize, sweeps) {
        var invC = 1 / c;
        for (var k = 0; k < sweeps; k++) {
          for (var j = 1; j <= height; j++) {
            var lastRow = (j - 1) * rowSize, currentRow = j * rowSize, nextRow = (j + 1) * rowSize;
            var lastX = x[currentRow];
            ++currentRow;
            for (var i = 1; i <= width; i++)
              lastX = x[currentRow] = (x0[currentRow] + a * (lastX + x[++currentRow] + x[++lastRow] + x[++nextRow])) * invC;
          }
          bump(x);
        }
      }
      function make(n, f) { var a = []; for (var i = 0; i < n; i++) a.push(f(i)); return a; }
      function digest(x) { var h = 0; for (var i = 0; i < x.length; i++) h = (h * 31 + (Object.is(x[i], -0) ? 7 : x[i] !== x[i] ? 11 : Math.floor(x[i] * 4096))) | 0; return h; }
      var log = [], out = [];
      function run(width, height, a, c, fill, fill0, alias, poke) {
        var rowSize = width + 2, n = rowSize * (height + 2);
        var x = make(n, fill), x0 = alias ? x : make(n, fill0);
        if (poke) x[3 * rowSize + 4] = { valueOf: function () { log.push("valueOf"); return 2; } };
        for (var r = 0; r < 40; r++) sweep(x, x0, a, c, width, height, rowSize, 3);
        out.push(digest(x));
      }
      run(8, 6, 1, 4, function (i) { return (i % 7) * 0.25 + 0.5; }, function (i) { return (i % 5) * 0.125; }, false, false);
      run(8, 7, 1, 4, function (i) { return (i % 7) * 0.25 + 0.5; }, function (i) { return (i % 5) * 0.125; }, false, false);
      run(6, 4, 0, 1, function (i) { return i % 3; }, function (i) { return i % 9 - 4; }, false, false);
      run(6, 4, 1, 3, function (i) { return i === 20 ? NaN : -0; }, function (i) { return i % 4 ? -0 : 0; }, false, false);
      run(8, 6, 1, 4, function (i) { return (i % 7) * 0.25 + 0.5; }, function (i) { return (i % 5) * 0.125; }, false, true);
      run(8, 6, 0.5, 2.5, function (i) { return (i % 7) * 0.25 + 0.5; }, null, true, false);
      print(out.join(" ") + " " + log.length);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_wavefront_pairs_keep_stencil_sweep_results() {
    // A Gauss-Seidel sweep's row loop runs natively: each case reads what program order
    // reads, bit for bit: an odd last row, integral results,
    // signed zeros and NaN, an element whose `valueOf` runs (which restores the pair and
    // leaves for the general path), and an array read and written as one (not entered).
    let source = WAVEFRONT_SOURCE;
    let expected = ["2081041934 -575006534 -311107584 -869203481 2081041934 -1370797326 2"];
    let program = Engine::specialize(source, "osr-wavefront.js").unwrap();
    let interpreted = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(interpreted.borrow().as_slice(), expected);
    let function_id = function_named(&program, "sweep");
    for policy in quench_runtime::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.program_state.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{policy:?}");
        if !crate::compiled::loop_tier_compiles(policy) {
            continue;
        }
        let osr = main_osr(&compiled, function_id);
        assert!(
            osr.native_region_runs > 0,
            "no native sweep under {policy:?}: {osr:?}"
        );
    }
}

/// The program of the full-backing append test.
const FULL_BACKING_SOURCE: &str = r#"
      function fill(n) {
        var a = [];
        for (var i = 0; i < n; i++) a[i] = (i * 7 + 3) & 255;
        return a;
      }
      var sum = 0;
      for (var k = 0; k < 3000; k++) {
        var a = fill(40 + (k & 7));
        sum = (sum * 31 + a[a.length - 1] + a.length) | 0;
      }
      print(sum);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_appends_past_a_full_backing_keep_the_region_native() {
    // Each call appends to a fresh array past its backing's capacity (V8-v7 Crypto's
    // `bnpMultiplyTo` into a new `BigInteger`): the general path grows the backing and the
    // region keeps running natively, through more such exits than a region may take of
    // values leaving the subset.
    let source = FULL_BACKING_SOURCE;
    let program = Engine::specialize(source, "osr-append-grow.js").unwrap();
    let interpreted = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted.clone()))
        .execute(&program)
        .unwrap();
    let expected = interpreted.borrow().clone();
    let function_id = function_named(&program, "fill");
    for policy in quench_runtime::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.program_state.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();
        assert_eq!(*output.borrow(), expected, "{policy:?}");
        if !crate::compiled::loop_tier_compiles(policy) {
            continue;
        }
        let osr = main_osr(&compiled, function_id);
        // The lane path enters the loop once per call and leaves only where a reserve or
        // collection debt needs the VM; the old lowering re-entered at each capacity growth.
        assert!(
            osr.native_region_runs > 0,
            "fill left native code under {policy:?}: {osr:?}"
        );
        assert!(osr.exits < osr.native_region_runs, "{policy:?}: {osr:?}");
    }
}
