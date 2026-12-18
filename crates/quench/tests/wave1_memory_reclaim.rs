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

const LUA_HYBRID_TABLE_PROGRAM: &str = r#"
local m = {}
m.n = 128
for i = 1, 128 do m[i] = { v = i * 3 } end
assert(#m == 128 and m.n == 128)
local ip_sum = 0
for _, entry in ipairs(m) do ip_sum = ip_sum + entry.v end
assert(ip_sum == 128 * 129 / 2 * 3)

local rev = {}
rev.tag = "rev"
local key_obj = { id = 7 }
rev[0] = "zero"
rev[-5] = "neg"
rev[1.5] = "frac"
rev[key_obj] = "obj"
for i = 64, 1, -1 do rev[i] = { k = i * 2 } end
assert(#rev == 64)
local isum = 0
for _, v in ipairs(rev) do isum = isum + v.k end
assert(isum == 64 * 65)

local gap = {}
gap[1] = 10
gap[25] = { g = 25 }
gap[12] = { g = 12 }
gap[26] = { g = 26 }
assert(gap[25].g == 25 and gap[12].g == 12 and gap[26].g == 26)
gap[1] = nil
assert(gap[1] == nil)

local seen, count = {}, 0
for k in pairs(rev) do
    assert(seen[k] == nil, "duplicate key in pairs")
    seen[k] = true
    count = count + 1
end
assert(count == 69 and rev[0] == "zero" and rev[-5] == "neg" and rev[1.5] == "frac" and rev[key_obj] == "obj")

for c = 1, 50000 do local _ = { a = c, b = { x = c } } end
for i = 1, 32 do rev[i] = { k = i * 10 } end
for c = 1, 50000 do local _ = { c, c + 1, { y = c } } end
for i = 1, 32 do assert(rev[i].k == i * 10) end
for i = 33, 64 do assert(rev[i].k == i * 2) end
for i = 1, 128 do assert(m[i].v == i * 3) end
assert(rev[key_obj] == "obj" and gap[25].g == 25)
print("ok")
"#;

const JS_ORDINARY_INDEX_PROGRAM: &str = r#"
const o = { a: 1 };
o[0] = 10;
o[1] = 20;
const k1 = Object.keys(o).join(",");
delete o[0];
const k2 = Object.keys(o).join(",");
console.log(`${0 in o}|${o[1]}|${o.a}|${k1}|${k2}`);
"#;

#[test]
fn lua_hybrid_tables_rehash_and_retain_across_gc_and_modes() {
    let script = std::env::temp_dir().join(format!("wave2a_hybrid_{}.lua", std::process::id()));
    std::fs::write(&script, LUA_HYBRID_TABLE_PROGRAM).expect("write temp lua");
    let path = script.to_str().expect("utf-8 temp path");
    for mode in [Some("--no-jit"), None] {
        let out = run_quench(mode, &[path]);
        assert_eq!(out, "ok\n", "mode={mode:?}");
    }
    let _ = std::fs::remove_file(&script);
}

#[test]
fn js_ordinary_object_zero_based_elements_unaffected() {
    for mode in [Some("--no-jit"), None] {
        let out = run_quench(mode, &["-e", JS_ORDINARY_INDEX_PROGRAM]);
        assert_eq!(out, "false|20|1|0,1,a|1,a\n", "mode={mode:?}");
    }
}

const JS_ROPE_EVAL_RECLAIM_PROGRAM: &str = r#"
const payload = "/* " + "a".repeat(512 * 1024 - 6) + " */";
const indirectEval = eval;
const baseRss = process.memoryUsage().rss;
for (let i = 0; i < 50; i++) {
    const src = `function test${i}() {\n${payload}\nreturn ${i};\n}`;
    if (src[0] !== "f" || src.charCodeAt(0) !== 102 || src.charAt(10) !== "e") {
        throw new Error("bad rope read");
    }
    if (src.length !== payload.length + `function test${i}() {\n\nreturn ${i};\n}`.length) {
        throw new Error("bad rope length");
    }
    indirectEval(src);
}
for (let i = 0; i < 30; i++) {
    const idx = i % 5;
    const hitSrc = `function cachedHit${idx}() {\n${payload}\nreturn ${idx};\n}`;
    indirectEval(hitSrc);
}
const rssDelta = process.memoryUsage().rss - baseRss;
const bounded = rssDelta < 64 * 1024 * 1024;
const expectedZeroLen = (`function test0() {\n` + payload + `\nreturn 0;\n}`).length;
const expectedHitLen = (`function cachedHit4() {\n` + payload + `\nreturn 4;\n}`).length;
console.log(`${test0()}|${test49()}|${cachedHit4()}|${test0.toString().length === expectedZeroLen}|${cachedHit4.toString().length === expectedHitLen}|${test49.toString().startsWith("function test49()")}|${bounded}`);
"#;

const JS_ROPE_SEMANTICS_PROGRAM: &str = r#"
let plusChain = "a".repeat(600);
for (let i = 0; i < 100; i++) {
    plusChain = plusChain + String.fromCharCode(65 + (i % 26));
}
let methodArgs = [];
for (let i = 0; i < 100; i++) methodArgs.push(String.fromCharCode(97 + (i % 26)));
const methodChain = "Z".repeat(600).concat(...methodArgs);
const chainChecks = [
    plusChain[0],
    plusChain[599],
    plusChain[600],
    plusChain.charAt(699),
    plusChain.charCodeAt(650),
    methodChain[600],
    methodChain.charAt(699),
].join(",");

const wide = "\u00e9".repeat(600) + "\u{1F600}" + "z".repeat(600);
const wideChecks = [
    wide.length,
    wide[599],
    wide.charCodeAt(600),
    wide.charCodeAt(601),
    wide.charAt(602),
].join(",");

const flat1728 = "a".repeat(1728);
const ropeA = "a".repeat(513) + "a".repeat(700) + "a".repeat(515);
const ropeB = ("a".repeat(521) + "a".repeat(692)) + "a".repeat(515);
const ropeEqOk = ropeA === flat1728 && ropeA === ropeB;
const mapA = new Map([[flat1728, 77]]);
const mapB = new Map([[ropeB, 88]]);
const ropeMapOk = mapA.get(ropeA) === 77 && mapA.get(ropeB) === 77 && mapB.get(flat1728) === 88;

const p20 = "a".repeat(1 << 20);
const p21 = p20 + p20;
const p22 = p21 + p21;
const p23 = p22 + p22;
const p24 = p23 + p23;
const p25 = p24 + p24;
const p26 = p25 + p25;
const p27 = p26 + p26;
const p28 = p27 + p27;
const nearMax = p28 + p27 + p26 + p25 + p24 + p23 + p22 + p21 + "a".repeat(2097120);
let tplTouched = false;
let tplThrew = false;
try {
    void `${nearMax}${"1234567"}${{ toString() { tplTouched = true; return "XY"; } }}`;
} catch (e) {
    tplThrew = e instanceof RangeError;
}
let addTouched = false;
let addThrew = false;
try {
    void (nearMax + { toString() { addTouched = true; return "123456789"; } });
} catch (e) {
    addThrew = e instanceof RangeError;
}
console.log(`${chainChecks}|${wideChecks}|${ropeEqOk}|${ropeMapOk}|${tplTouched}|${tplThrew}|${addTouched}|${addThrew}`);
"#;

#[test]
fn js_heap_ropes_avoid_eval_copy_and_preserve_semantics_across_modes() {
    for mode in [Some("--no-jit"), None] {
        let eval_out = run_quench(mode, &["-e", JS_ROPE_EVAL_RECLAIM_PROGRAM]);
        assert_eq!(eval_out, "0|49|4|true|true|true|true\n", "mode={mode:?}");
        let sem_out = run_quench(mode, &["-e", JS_ROPE_SEMANTICS_PROGRAM]);
        assert_eq!(
            sem_out, "a,a,A,V,89,a,v|1202,\u{e9},55357,56832,z|true|true|true|true|true|true\n",
            "mode={mode:?}"
        );
    }
}

#[cfg(feature = "wasm")]
#[test]
fn wasm_frame_target_js_import_preserves_results_across_modes() {
    let wat = r#"
        (module
            (type $sig (func (param i32) (result i32)))
            (import "env" "frame_fn" (func $frame_fn (type $sig)))
            (table 1 funcref)
            (elem (i32.const 0) $frame_fn)
            (func $run_loop (export "run") (param $n i32) (result i32)
                (local $i i32)
                (local $sum i32)
                (loop $l
                    (local.set $sum (i32.add (local.get $sum) (call $frame_fn (local.get $i))))
                    (local.set $sum (i32.add (local.get $sum)
                        (call_indirect (type $sig) (local.get $i) (i32.const 0))))
                    (local.set $i (i32.add (local.get $i) (i32.const 1)))
                    (br_if $l (i32.lt_s (local.get $i) (local.get $n))))
                (local.get $sum)))
    "#;
    let buf = wast::parser::ParseBuffer::new(wat).unwrap();
    let mut parsed: wast::Wat<'_> = wast::parser::parse(&buf).unwrap();
    let bytes = parsed.encode().unwrap();
    let byte_list: Vec<String> = bytes.iter().map(|b| b.to_string()).collect();
    let script = format!(
        "const bytes = new Uint8Array([{}]);\n\
         function makeFrameFn(bias) {{\n\
             return function(x) {{ with ({{ bias }}) {{ eval(''); return (x + bias) | 0; }} }};\n\
         }}\n\
         const inst = new WebAssembly.Instance(new WebAssembly.Module(bytes), {{ env: {{ frame_fn: makeFrameFn(3) }} }});\n\
         console.log(inst.exports.run(200));\n",
        byte_list.join(",")
    );
    for mode in [Some("--no-jit"), None] {
        let out = run_quench(mode, &["-e", &script]);
        assert_eq!(out, "41000\n", "mode={mode:?}");
    }
}

const JS_WAVE_F3_INTRINSICS_AND_SIGNALS: &str = r#"
const origPush = Array.prototype.push;
Array.prototype.push = function () { return 999; };
Math.max = () => -1;
delete Object.prototype.hasOwnProperty;
const { Buffer } = require("node:buffer");
console.log(`${Buffer.from("ok").toString()}|${[1].push(2)}|${Math.max(1, 2)}|${"hasOwnProperty" in Object.prototype}`);
Array.prototype.push = origPush;
let sigCount = 0;
process.on("SIGUSR1", () => {
    sigCount++;
    console.log(`sig:${sigCount}`);
    process.exit(0);
});
process.kill(process.pid, "SIGUSR1");
setTimeout(() => process.exit(2), 500);
"#;

#[test]
fn wave_f3_main_thread_signals_reactive_intrinsics_and_source_kind() {
    let dir = std::env::temp_dir().join(format!("wave_f3_sk_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(dir.join("package.json"), "{}\n").expect("write pkg");
    let cases = [
        ("plain.js", "const my_import_val = 7; console.log(my_import_val);\n", "7\n"),
        ("mod_exports.js", "let exports = 11; console.log(exports);\n", "11\n"),
        ("mod_unicode.js", "let \\u0065xports = 13; console.log(exports);\n", "13\n"),
        ("mod_esm.js", "export const x = 17; console.log(x);\n", "17\n"),
    ];
    for mode in [Some("--no-jit"), None] {
        let out = run_quench(mode, &["-e", JS_WAVE_F3_INTRINSICS_AND_SIGNALS]);
        assert_eq!(out, "ok|999|-1|false\nsig:1\n", "mode={mode:?}");
        for (name, src, expected) in cases {
            let p = dir.join(name);
            std::fs::write(&p, src).expect("write case");
            assert_eq!(run_quench(mode, &[p.to_str().unwrap()]), expected, "{name}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

