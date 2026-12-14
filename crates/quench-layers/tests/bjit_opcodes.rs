//! Per-opcode BaseJIT differential: each family of opcodes runs in a hot loop under `--b-jit`
//! (loop regions built from stencils, every instruction lowered by a row, a helper step or a
//! leave) and in the interpreter, and the two must end identically. The interpreter is the
//! semantic source, so a difference is a b-jit bug. The families are the opcode groups of the
//! bytecode: numeric, relational and branch rows, element and field access, iteration, spread,
//! classes and private names, closures and calls, exceptions (caught in the function, escaping it),
//! `typeof`, `instanceof` and `in`, block scopes, control flow, generators and
//! late type flips that make compiled code leave through its guards.

use quench_runtime::{Engine, ExecutionMode, DepthCap, Runtime, SystemHost};
#[path = "bjit_opcodes/opcode_families.rs"]
mod opcode_families;
use opcode_families::*;

/// Iterations of each family's loop, and runs of the function that holds it: past the tier
/// thresholds of a loop region.
const HOT: u32 = 2_000;
const REPEATS: u32 = 6;

/// Callees, classes and generators the loop bodies use.
const PRELUDE: &str = "var captured = 3;
function mk(n) { return function () { return n + captured; }; }
function add(a, b) { return a + b; }
function C() { this.v = 1; }
C.prototype.get = function () { return this.v; };
class K { x = 1; #p = 2; static s = 3; get y() { return this.#p; } has(o) { return #p in o; } }
function* gen(n) { for (var j = 0; j < n; j++) yield j; }
var kk = new K();
globalThis.gcount = 0;
function P2(a, b) { this.a = a; this.b = b; }
function Q(v) { this.f = v; }
var setterHits = 0;
var mkClass = () => class { #n = 1; #m() { return 2; } static #s = 3; bump() { return this.#n++; } call() { return this.#m(); } static has(o) { return #n in o; } static sget() { return this.#s; } };
var PA = mkClass(), PB = mkClass();
var pa = new PA(), pb = new PB();
";

/// A program that runs `body` hot and ends by throwing a digest of what it computed, so the
/// outcome of a run is the whole of its observable state.
fn program(body: &str) -> String {
    format!(
        "{PRELUDE}function run(n) {{ var acc = 0, s = '', t = 0, o = {{p: 1, q: 2}}, arr = [1, 2, 3, 4];
  for (var i = 0; i < n; i++) {{ {body} }}
  return acc + '|' + s + '|' + String(t) + '|' + JSON.stringify(o) + '|' + JSON.stringify(arr); }}
var out = ''; for (var k = 0; k < {REPEATS}; k++) out += run({HOT}) + ';';
throw out;
"
    )
}

fn run(source: &str, mode: ExecutionMode) -> String {
    let outcome = Engine::specialize(source, "bjit-opcodes.js")
        .map_err(|errors| format!("{errors:?}"))
        .and_then(|program| {
            let mut runtime = Runtime::new(SystemHost);
            runtime.set_execution_mode(mode);
            runtime.execute(&program).map_err(|error| error.to_string())
        });
    format!("{outcome:?}")
}

#[test]
fn every_opcode_family_ends_in_b_jit_as_the_interpreter_does() {
    quench_runtime::jit_mode::set_process(DepthCap::B_JIT);
    let mut divergent = Vec::new();
    for (family, body) in FAMILIES {
        let source = program(body);
        eprintln!("family {family}");
        let interpreted = run(&source, ExecutionMode::Interpreted);
        assert!(
            interpreted.contains('|'),
            "{family} did not run to its digest: {interpreted}"
        );
        let compiled = run(&source, ExecutionMode::Compiled);
        if interpreted != compiled {
            divergent.push(format!(
                "{family}:\n  interpreter {interpreted}\n  b-jit {compiled}"
            ));
        }
    }
    assert!(
        divergent.is_empty(),
        "{} of {} families diverge\n{}",
        divergent.len(),
        FAMILIES.len(),
        divergent.join("\n")
    );
}

// Links the runtime layer crates (quench-layers).
extern crate quench_layers;
