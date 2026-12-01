//! VM regressions: osr call inlining.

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
#[cfg(not(quench_profiled))]
fn shared_osr_captured_and_parameter_callees_preserve_gc_throw_and_coercion_once() {
    crate::vm::tier_policy::force_admission();
    for scoped in [false, true] {
        for captured in [false, true] {
            let call = if captured { "f()" } else { "g()" };
            let source = format!(
                r#"
            let calls = 0, coercions = 0, caught = 0, seconds = 0;
            const marker = {{ identity: 'original' }};
            const operand = {{ valueOf() {{ coercions++; return 7; }} }};
            let f = function first() {{ return step(); }};
            function step() {{
                calls++;
                if (calls % 64 === 0) $262.gc();
                if (calls === 1500) {{ f = second; $262.gc(); }}
                if (calls === 1999) throw marker;
                return +operand;
            }}
            function second() {{ seconds++; return step(); }}
            function run(g) {{ for (let i = 0; i < 10; i += 1) {call}; }}
            for (let n = 0; n < 200; n++) {{
                try {{ run(f); }} catch (error) {{
                    if (error !== marker) throw Error('throw identity');
                    caught++;
                }}
            }}
            const last = f();
            print(calls + ' ' + coercions + ' ' + caught + ' ' + last + ' ' + seconds);
        "#
            );
            let source = if scoped {
                format!("(function scope() {{ {source} }})();")
            } else {
                source
            };
            let program = Engine::specialize(&source, "osr-captured-call-entry.js").unwrap();
            let function = function_named(&program, "run");
            let interpreted = Rc::new(RefCell::new(Vec::new()));
            Vm::new(TestHost::writing_to(interpreted.clone()).with_test262())
                .execute(&program)
                .unwrap();
            assert_eq!(interpreted.borrow().as_slice(), ["2000 1999 1 7 500"]);
            let output = Rc::new(RefCell::new(Vec::new()));
            let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
            vm.set_execution_mode(crate::ExecutionMode::Compiled);
            vm.programs.enable_js_jit_diagnostics();
            vm.execute(&program).unwrap();
            assert_eq!(output.borrow().as_slice(), interpreted.borrow().as_slice());
            let diagnostics = vm
                .programs
                .views_in_lane(super::super::program_store::ProgramId::MAIN)
                .unwrap()
                .get(function)
                .and_then(super::super::program_store::derived_lane_view)
                .unwrap()
                .osr_diagnostics();
            assert!(
                diagnostics.compile_successes > 0
                    && diagnostics.native_region_runs > 0
                    && diagnostics
                        .sites
                        .iter()
                        .any(|site| !site.call_boundary_pcs.is_empty()),
                "scoped={scoped} captured={captured}: exact-PC call boundary must run natively: {diagnostics:?}"
            );
            assert_eq!(
                diagnostics.entry_guard_misses, 0,
                "scoped={scoped} captured={captured}: a boxed callee must not be guarded as a Number: {diagnostics:?}"
            );
        }
    }
}

/// The `source` text of `shared_osr_inlines_plain_captured_callee_with_identity_guard`.
const SHARED_OSR_INLINES_PLAIN_CAPTURED_CALLEE_WITH_IDENTITY_GUARD_SOURCE: &str = r#"
          (function scope() {
            let identity = function identity(x) { 'use strict'; return x; };
            function callShape(n, value) {
              let sum = 0;
              for (let i = 0; i < n; i++) sum += identity(value);
              return sum;
            }
            let sum = 0;
            for (let warm = 0; warm < 40; warm++) sum += callShape(2000, 2);
            print(sum);
            print(callShape(10, 2147483647));
            let coercions = 0;
            print(callShape(10, { valueOf() { coercions++; $262.gc(); return 3; } }));
            print(coercions);
            identity = function replacement(x) { 'use strict'; return x + 7; };
            $262.gc();
            print(callShape(20, 2));
            let effects = 0;
            const marker = {};
            const value = { valueOf() {
              effects++; $262.gc();
              identity = function after(x) { 'use strict'; return 11; };
              print(callShape(3, 2));
              if (effects === 1) throw marker;
              return 3;
            } };
            try { callShape(20, value); } catch (error) { print(error === marker); }
            print(effects);
            print(callShape(20, 2));
          })();
        "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_inlines_plain_captured_callee_with_identity_guard() {
    for strict in [false, true] {
        let source = SHARED_OSR_INLINES_PLAIN_CAPTURED_CALLEE_WITH_IDENTITY_GUARD_SOURCE;
        let source = source.replace("'use strict';", if strict { "'use strict';" } else { "" });
        let program = Engine::specialize(&source, "captured-inline-identity.js").unwrap();
        let function = program
            .functions
            .iter()
            .position(|function| {
                function
                    .header()
                    .name
                    .is_some_and(|name| &program.atoms[name as usize] == "callShape")
            })
            .unwrap();
        let expected = Rc::new(RefCell::new(Vec::new()));
        Vm::new(TestHost::writing_to(expected.clone()).with_test262())
            .execute(&program)
            .unwrap();
        assert_eq!(
            expected.borrow().as_slice(),
            [
                "160000",
                "21474836470",
                "30",
                "10",
                "180",
                "33",
                "true",
                "1",
                "220"
            ]
        );
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
        vm.set_execution_mode(crate::ExecutionMode::Compiled);
        vm.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        assert_eq!(*output.borrow(), *expected.borrow());
        let diagnostics = vm
            .programs
            .views_in_lane(super::super::program_store::ProgramId::MAIN)
            .unwrap()
            .get(function)
            .and_then(super::super::program_store::derived_lane_view)
            .unwrap()
            .osr_diagnostics();
        assert!(
            diagnostics.native_region_runs > diagnostics.exits + 20,
            "captured callee must execute completed native bodies, not call-boundary exits: {diagnostics:?}"
        );
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_call_result_is_not_an_incoming_number() {
    crate::vm::tier_policy::force_admission();
    for bypass in [false, true] {
        let call = if bypass {
            "let value = 1; if (i < 5) value = g();"
        } else {
            "const value = g();"
        };
        let rounds = if bypass { 400 } else { 200 };
        let source = format!(
            r#"
            let calls = 0, coercions = 0, caught = 0, checksum = 0;
            const marker = {{ identity: 'original' }};
            function make() {{
                calls++;
                if (calls % 64 === 0) $262.gc();
                if (calls === 1999) throw marker;
                const number = calls;
                return {{ valueOf() {{ coercions++; if (coercions % 64 === 0) $262.gc(); return number; }} }};
            }}
            function run(g) {{
                let total = 0;
                for (let i = 0; i < 10; i++) {{
                    total += 3;
                    {call}
                    total += +value;
                }}
                return total;
            }}
            for (let n = 0; n < {rounds}; n++) {{
                try {{ checksum += run(make); }} catch (error) {{
                    if (error !== marker) throw Error('throw identity');
                    caught++;
                }}
            }}
            print(calls + ' ' + coercions + ' ' + caught + ' ' + checksum);
        "#
        );
        let program = Engine::specialize(&source, "osr-call-result-entry.js").unwrap();
        let function = function_named(&program, "run");
        let interpreted = Rc::new(RefCell::new(Vec::new()));
        Vm::new(TestHost::writing_to(interpreted.clone()).with_test262())
            .execute(&program)
            .unwrap();
        assert!(interpreted.borrow()[0].starts_with("1999 1998 1 "));
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
        vm.set_execution_mode(crate::ExecutionMode::Compiled);
        vm.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), interpreted.borrow().as_slice());
        let diagnostics = vm
            .programs
            .views_in_lane(super::super::program_store::ProgramId::MAIN)
            .unwrap()
            .get(function)
            .and_then(super::super::program_store::derived_lane_view)
            .unwrap()
            .osr_diagnostics();
        // The call is a step the region makes in place, so its result enters the region's
        // registers without a leave.
        assert!(
            diagnostics.compile_successes > 0
                && diagnostics.native_region_runs > 0
                && diagnostics.exits == 0,
            "bypass={bypass}: {diagnostics:?}"
        );
        assert_eq!(
            diagnostics.entry_guard_misses, 0,
            "bypass={bypass}: {diagnostics:?}"
        );
    }
}

/// The program source of `shared_osr_inlines_method_calls_in_a_loop`.
const SHARED_OSR_INLINES_METHOD_CALLS_IN_A_LOOP_SOURCE: &str = r#"
function am3(i,x,w,j,c,n) {
  var this_array = this.array;
  var w_array    = w.array;
  var xl = x&0x3fff, xh = x>>14;
  while(--n >= 0) {
    var l = this_array[i]&0x3fff;
    var h = this_array[i++]>>14;
    var m = xh*l+h*xl;
    l = xl*l+((m&0x3fff)<<14)+w_array[j]+c;
    c = (l>>28)+(m>>14)+xh*h;
    w_array[j++] = l&0xfffffff;
  }
  return c;
}
function B(n) { this.array = []; this.t = n; for (var k = 0; k < n; k++) this.array.push((k * 2654435761) & 0xfffffff); }
B.prototype.am = am3;
function sq(x, r) {
  var x_array = x.array, r_array = r.array, s = 0;
  for (var i = 0; i < x.t - 1; ++i) {
    var c = x.am(i, x_array[i], r, 2 * i, 0, 1);
    s = (s + c + x.am(i + 1, 2 * x_array[i], r, 2 * i + 1, c, x.t - i - 1)) | 0;
  }
  return s;
}
var a = new B(40), w = new B(100), t = 0;
for (var q = 0; q < 3000; q++) t = (t + sq(a, w)) | 0;
print(t + " " + w.array[5] + " " + w.array[77]);

    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_inlines_method_calls_in_a_loop() {
    crate::vm::tier_policy::force_admission();
    // Each iteration calls `x.am` twice: the region runs am3 in place, its object
    // parameter bound to the caller register it was moved from.
    let source = SHARED_OSR_INLINES_METHOD_CALLS_IN_A_LOOP_SOURCE;
    let program = Engine::specialize(source, "osr-inline-calls.js").unwrap();
    let function_id = function_index_named(&program, "sq");
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    for policy in crate::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();

        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
        let osr = main_osr(&compiled, function_id);
        let compiles = super::super::compiled::loop_tier_compiles(policy);
        assert_eq!(
            osr.currently_compiled_sites,
            usize::from(compiles),
            "inlining loop native code under {policy:?}"
        );
        assert_eq!(
            osr.native_region_runs > 0,
            compiles,
            "inlining loop native runs under {policy:?}"
        );
    }
}

/// The program source of `shared_osr_inlined_callee_leaves_through_its_activation`.
const SHARED_OSR_INLINED_CALLEE_LEAVES_THROUGH_ITS_ACTIVATION_SOURCE: &str = r#"
function addRun(src, w, j, n, c) {
  var w_array = w.arr, s_array = src.arr;
  var s = c;
  while (--n >= 0) {
    s = s + s_array[j];
    w_array[j++] = s & 1023;
  }
  return s;
}
function Box(n) { this.arr = []; for (var k = 0; k < n; k++) this.arr.push(k % 13); }
Box.prototype.run = addRun;
function drive(x, src, w, rounds) {
  var t = 0;
  for (var i = 0; i < rounds; i++) {
    var c = x.run(src, w, i & 31, 20, i);
    t = (t + (c | 0)) | 0;
  }
  return t;
}
var x = new Box(10), src = new Box(100), w = new Box(100), total = 0;
for (var q = 0; q < 300; q++) total = (total + drive(x, src, w, 200)) | 0;
src.arr[40] = 3.25;     // doubles from here on: widening inside the callee
for (var q = 0; q < 20; q++) total = (total + drive(x, src, w, 200)) | 0;
src.arr[44] = "9";      // a string: every pass reaching it leaves mid-callee
for (var q = 0; q < 20; q++) total = (total + drive(x, src, w, 200)) | 0;
print(total + " " + w.arr.slice(35, 50).join(","));

    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_inlined_callee_leaves_through_its_activation() {
    crate::vm::tier_policy::force_admission();
    // An element the inlined callee reads leaves the subset partway through its loop: native
    // code leaves at the callee's instruction, whose activation the interpreter finishes.
    let source = SHARED_OSR_INLINED_CALLEE_LEAVES_THROUGH_ITS_ACTIVATION_SOURCE;
    let program = Engine::specialize(source, "osr-inline-exits.js").unwrap();
    let function_id = function_index_named(&program, "drive");
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    for policy in crate::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();

        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
        let osr = main_osr(&compiled, function_id);
        let compiles = super::super::compiled::loop_tier_compiles(policy);
        assert_eq!(
            osr.currently_compiled_sites,
            usize::from(compiles),
            "inlining loop native code under {policy:?}"
        );
        assert_eq!(
            osr.native_region_runs > 0,
            compiles,
            "inlining loop native runs under {policy:?}"
        );
        if compiles {
            assert!(
                osr.exits > 0,
                "no exit left an inlined callee under {policy:?}"
            );
        }
    }
}

/// The program source of `shared_osr_inlines_calls_on_a_receiver_a_field_read_gives`.
const SHARED_OSR_INLINES_CALLS_ON_A_RECEIVER_A_FIELD_READ_GIVES_SOURCE: &str = r#"(function () {
var DM = 0xfffffff, DV = 0x10000000;
function am3(i,x,w,j,c,n) {
  var this_array = this.array;
  var w_array    = w.array;
  var xl = x&0x3fff, xh = x>>14;
  while(--n >= 0) {
    var l = this_array[i]&0x3fff;
    var h = this_array[i++]>>14;
    var m = xh*l+h*xl;
    l = xl*l+((m&0x3fff)<<14)+w_array[j]+c;
    c = (l>>28)+(m>>14)+xh*h;
    w_array[j++] = l&0xfffffff;
  }
  return c;
}
function B(n, seed) { this.array = []; this.t = n; for (var k = 0; k < n; k++) this.array.push(((k + seed) * 2654435761) & 0xfffffff); }
B.prototype.am = am3;
function M(m) { this.m = m; this.mpl = 0x1234; this.mph = 0x56; this.um = 0x7fff; }
M.prototype.reduce = function reduce(x) {
  var x_array = x.array;
  for (var i = 0; i < this.m.t; ++i) {
    var j = x_array[i]&0x7fff;
    var u0 = (j*this.mpl+(((j*this.mph+(x_array[i]>>15)*this.mpl)&this.um)<<15))&DM;
    j = i+this.m.t;
    x_array[j] += this.m.am(0,u0,x,i,0,this.m.t);
    while(x_array[j] >= DV) { x_array[j] -= DV; x_array[++j]++; }
  }
  var s = 0;
  for (var k = 0; k < x_array.length; k++) s = (s * 31 + x_array[k]) | 0;
  return s;
};
var mod = new M(new B(30, 7)), t = 0;
for (var q = 0; q < 2000; q++) { var x = new B(61, q); x.array.push(0); t = (t + mod.reduce(x)) | 0; }
print(t);
})();
"#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_inlines_calls_on_a_receiver_a_field_read_gives() {
    crate::vm::tier_policy::force_admission();
    // `reduce` calls `this.m.am(…)` and reads `this.m.t`, a nested field: its loop runs am3
    // in place, the receiver the value of `this.m` at entry.
    // Wrapped in a function, as a CommonJS module is, so `DM` and `DV` are captures.
    let source = SHARED_OSR_INLINES_CALLS_ON_A_RECEIVER_A_FIELD_READ_GIVES_SOURCE;
    let program = Engine::specialize(source, "osr-inline-field-receiver.js").unwrap();
    let function = |wanted: &str| {
        program
            .functions
            .iter()
            .position(|function| {
                function
                    .header()
                    .name
                    .is_some_and(|name| &program.atoms[name as usize] == wanted)
            })
            .unwrap()
    };
    let (am3, reduce) = (function("am3"), function("reduce"));
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(interpreted_output.borrow().as_slice(), ["-1925714172"]);
    for policy in crate::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();

        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
        if !super::super::compiled::loop_tier_compiles(policy) {
            continue;
        }
        let osr = |function: usize| main_osr(&compiled, function);
        let (callee, caller) = (osr(am3), osr(reduce));
        assert!(
            caller.native_region_runs > 0,
            "no native caller run under {policy:?}: {caller:?}"
        );
        // Out of line, am3's loop would run once per call, 2000 reductions of 30 calls; the
        // caller enters native code at its first backward jump, so a reduction's first
        // call still runs out of line.
        let calls = 2000 * 30;
        assert!(
            callee.native_region_runs * 40 < calls,
            "am3 ran out of line under {policy:?}: {callee:?} against {caller:?}"
        );
    }
}
