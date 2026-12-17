//! End-to-end Wave 1 memory reclamation checks for secondary realms, records, slots, and Lua.

use std::process::Command;

const EXPECTED_JS_OUTPUT: &str = "42|true|true|8000\n";
const EXPECTED_LUA_OUTPUT: &str = "1000\n";

const JS_RECLAIM_PROGRAM: &str = r#"
const vm = require("node:vm");
const kept = vm.runInNewContext("(() => 42)");
function spinContexts(n) {
    for (let i = 0; i < n; i++) {
        const sandbox = { idx: i };
        vm.createContext(sandbox);
        vm.runInContext(
            "let x = idx; const m = new Map([[x, new RegExp('a' + x)]]); Promise.resolve(new Error('e' + x));",
            sandbox,
        );
    }
}
spinContexts(40);
gc();
const rssWave1 = process.memoryUsage().rss;
spinContexts(40);
gc();
const rssWave2 = process.memoryUsage().rss;
const realmsBounded = rssWave2 <= rssWave1 * 2;

const keepMixed = [];
for (let i = 0; i < 64; i++) keepMixed.push([1, { k: i }, 2.5]);
for (let i = 0; i < 5000; i++) {
    const cap = { v: i };
    const fn = () => cap.v;
    const p = Promise.resolve(fn());
    const m = new Map([[i, p]]);
    const s = new Set([i]);
    s.values().next();
    m.clear();
    const mixed = [1, cap, 2.5];
    if (mixed[2] !== 2.5) throw new Error("mixed mismatch");
}
for (let i = 0; i < 20000; i++) ({ a: i });
const promotedOk =
    keepMixed.length === 64 && keepMixed[63][1].k === 63 && keepMixed[63][2] === 2.5;

for (let i = 0; i < 8000; i++) {
    const buf = new ArrayBuffer(16);
    new Uint8Array(buf)[0] = i & 255;
}
gc();
let reusedOk = 0;
for (let i = 0; i < 8000; i++) {
    const buf = new ArrayBuffer(16);
    const view = new Uint8Array(buf);
    view[0] = 7;
    if (buf.byteLength === 16 && view[0] === 7) reusedOk++;
}
console.log(`${kept()}|${realmsBounded}|${promotedOk}|${reusedOk}`);
"#;

const LUA_RECLAIM_PROGRAM: &str = r#"
local function churn(n)
    local kept = {}
    for i = 1, 1000 do kept[i] = i end
    for i = 1, n do
        local t = { a = i, b = "s" .. i }
        if t.a ~= i then error("bad table") end
    end
    return #kept
end
print(churn(40000))
"#;

const JS_INLINED_HINT_PROGRAM: &str = r#"
function Proto() {}
Proto.prototype.delta = 3;
function makeA(v) { const o = new Proto(); o.v = v; return o; }
function makeB(v) { const o = new Proto(); o.v = v; o.w = 1; return o; }
function leafRead(x) { return x.v + x.delta; }
function hotMono(a, n) {
    let acc = 0;
    for (let i = 0; i < n; i++) acc += leafRead(a);
    return acc;
}
function hotPoly(a, b, n) {
    let acc = 0;
    for (let i = 0; i < n; i++) acc += leafRead(a) + leafRead(b);
    return acc;
}
const a = makeA(1);
const b = makeB(2);
const warm = hotMono(a, 5000) + hotPoly(a, b, 5000);
const rssWarmup = process.memoryUsage().rss;
const main = hotMono(a, 200000) + hotPoly(a, b, 200000);
const rssAfter = process.memoryUsage().rss;
console.log(`${warm}|${main}|${rssAfter <= rssWarmup * 2}`);
"#;

fn run_quench(flag: Option<&str>, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .args(flag)
        .args(args)
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench");
    assert!(
        output.status.success(),
        "flag={flag:?} args={args:?} stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8 stdout")
}

#[test]
fn js_reclaims_secondary_realms_records_arrays_and_slot_slabs() {
    for mode in [Some("--no-jit"), None] {
        let out = run_quench(mode, &["--expose-gc", "-e", JS_RECLAIM_PROGRAM]);
        assert_eq!(out, EXPECTED_JS_OUTPUT, "mode={mode:?}");
    }
}

const JS_ALTERNATING_HIERARCHY_PROGRAM: &str = r#"
function Base() {}
Base.prototype.step = function () { return 3; };
function Mid() {}
Mid.prototype = Object.create(Base.prototype);
function Direct() {}
Direct.prototype = Object.create(Base.prototype);
function Leaf() {}
Leaf.prototype = Object.create(Mid.prototype);
function run(a, b, n) {
    let acc = 0;
    for (let i = 0; i < n; i++) {
        const cur = (i & 1) === 0 ? a : b;
        acc += cur.step();
    }
    return acc;
}
const direct = new Direct();
const leaf = new Leaf();
const warm = run(direct, leaf, 5000);
const rssWarmup = process.memoryUsage().rss;
const main = run(direct, leaf, 200000);
const rssAfter = process.memoryUsage().rss;
Base.prototype.step = function () { return 7; };
const afterMutation = run(direct, leaf, 100);
console.log(`${warm}|${main}|${afterMutation}|${rssAfter <= rssWarmup * 2}`);
"#;

#[test]
fn js_inlined_view_prototype_hints_do_not_leak() {
    for mode in [Some("--no-jit"), None] {
        let out = run_quench(mode, &["-e", JS_INLINED_HINT_PROGRAM]);
        assert_eq!(out, "65000|2600000|true\n", "mode={mode:?}");
    }
}

#[test]
fn js_alternating_holder_and_inherited_prototype_hints_do_not_leak() {
    for mode in [Some("--no-jit"), None] {
        let out = run_quench(mode, &["-e", JS_ALTERNATING_HIERARCHY_PROGRAM]);
        assert_eq!(out, "15000|600000|700|true\n", "mode={mode:?}");
    }
}

#[test]
fn lua_collects_and_reclaims_across_modes() {
    let script = std::env::temp_dir().join(format!("wave1_lua_reclaim_{}.lua", std::process::id()));
    std::fs::write(&script, LUA_RECLAIM_PROGRAM).expect("write temp lua");
    let path = script.to_str().expect("utf-8 temp path");
    for mode in [Some("--no-jit"), None] {
        let out = run_quench(mode, &[path]);
        assert_eq!(out, EXPECTED_LUA_OUTPUT, "mode={mode:?}");
    }
    let _ = std::fs::remove_file(&script);
}
