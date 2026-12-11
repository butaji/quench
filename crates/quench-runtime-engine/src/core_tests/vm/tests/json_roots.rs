//! VM regressions: json roots.

use super::*;

/// Runs `source` as a script and returns the lines it printed.
fn run_script_output(source: &str, name: &str) -> Rc<RefCell<Vec<String>>> {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, name).unwrap())
        .unwrap();
    output
}

#[test]
fn json_parse_builds_the_same_values_with_and_without_a_reviver() {
    // Without a reviver values are built during the parse; with one, from the source tree.
    // Both give escapes, numbers, duplicate keys, key order and `__proto__` the same way.
    let source = "var text = '{\"b\":\"x\\\\ny\\\\u00e9\",\"2\":[1,-0,2.5e3,1E-2],\"a\":{\"__proto__\":{\"k\":1}},\"b\":true,\"\":null}';\n\
         var plain = JSON.parse(text), revived = JSON.parse(text, function (k, v) { return v; });\n\
         var describe = function (o) { return [Object.keys(o).join(), JSON.stringify(o), Object.is(o['2'][1], -0), Object.getPrototypeOf(o.a) === Object.prototype, Object.keys(o.a).join()].join('|'); };\n\
         var result = describe(plain) === describe(revived) ? describe(plain) : 'differs: ' + describe(plain) + ' / ' + describe(revived);";
    assert_eq!(
        global_text(source, "result"),
        "2,b,a,|{\"2\":[1,0,2500,0.01],\"b\":true,\"a\":{\"__proto__\":{\"k\":1}},\"\":null}|true|true|__proto__"
    );
}

/// The program source of `json_stringify_fast_path_keeps_the_full_algorithms_results`.
const JSON_STRINGIFY_FAST_PATH_KEEPS_THE_FULL_ALGORITHMS_RESULTS_SOURCE: &str = r#"
const out = [];
const S = (v, ...a) => out.push(String(JSON.stringify(v, ...a)));
S({ a: 1, b: 'two', c: [1, 2, 3], d: { e: true } }); S([]); S({}); S(null); S(undefined); S(() => 1); S(Symbol('x'));
S({ u: undefined, f() {}, s: Symbol('s'), n: null, nan: NaN, inf: -Infinity, z: -0, big: 1e21, small: 1e-7 });
S([undefined, () => 1, Symbol('y'), NaN]); S('quote " back \\ nl \n tab \t ctl \u0001 uni é 😀 lone \ud800');
S({ 2: 'b', 1: 'a', x: 'x', 0: 'z' }); S({ 'ke"y': 1, 'k\u0002': 2, 'é': 3 });
const o = { a: 1 }; Object.defineProperty(o, 'hidden', { value: 2, enumerable: false }); Object.defineProperty(o, 'g', { get() { return 'got'; }, enumerable: true }); S(o);
S({ d: new Date(0) }); S({ t: { toJSON(k) { return 'tj:' + k; } } }); S([1, , 3]); const sp = [1]; sp[5] = 6; S(sp);
(function () { S(arguments); })(1, 2); S(Object.create({ inherited: 1 })); S(new Map([[1, 2]])); S(new Number(5)); S(new String('s')); S(Object(true));
try { S({ b: 10n }); } catch (e) { out.push(e.constructor.name); }
const cyc = { a: {} }; cyc.a.self = cyc; try { S(cyc); } catch (e) { out.push(e.constructor.name); }
let deep = {}; let cur = deep; for (let i = 0; i < 100; i++) { cur.n = {}; cur = cur.n; } out.push(JSON.stringify(deep).length);
S({ a: [1, { b: 2 }] }, null, 2); S({ a: 1, b: 2 }, ['b']); S({ a: 1 }, (k, v) => (k === 'a' ? v + 1 : v));
Object.prototype.toJSON = function () { return 'proto'; }; S({ a: 1 }); delete Object.prototype.toJSON;
Array.prototype.toJSON = function () { return 'arr'; }; S([1]); delete Array.prototype.toJSON;
class K { constructor() { this.x = 1; this.y = [true]; } } S(new K()); S([new K(), { z: 'w' }]);
S({ __proto__: null, a: 1 }); const p = new Proxy({ a: 1 }, {}); S(p); S(new Uint8Array([1, 2]));
print(JSON.stringify(out));
"#;

#[test]
fn json_stringify_fast_path_keeps_the_full_algorithms_results() {
    // JSON.stringify of plain data takes the direct writer; replacers, gaps, toJSON on any link, accessors,
    // holes, arguments objects, boxed primitives, BigInt, cycles and depth keep the full algorithm.
    let source = JSON_STRINGIFY_FAST_PATH_KEEPS_THE_FULL_ALGORITHMS_RESULTS_SOURCE;
    let output = run_script_output(
        source,
        "json_stringify_fast_path_keeps_the_full_algorithms_results.js",
    );
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"["{\"a\":1,\"b\":\"two\",\"c\":[1,2,3],\"d\":{\"e\":true}}","[]","{}","null","undefined","undefined","undefined","{\"n\":null,\"nan\":null,\"inf\":null,\"z\":0,\"big\":1e+21,\"small\":1e-7}","[null,null,null,null]","\"quote \\\" back \\\\ nl \\n tab \\t ctl \\u0001 uni é 😀 lone \\ud800\"","{\"0\":\"z\",\"1\":\"a\",\"2\":\"b\",\"x\":\"x\"}","{\"ke\\\"y\":1,\"k\\u0002\":2,\"é\":3}","{\"a\":1,\"g\":\"got\"}","{\"d\":\"1970-01-01T00:00:00.000Z\"}","{\"t\":\"tj:t\"}","[1,null,3]","[1,null,null,null,null,6]","{\"0\":1,\"1\":2}","{}","{}","5","\"s\"","true","TypeError","TypeError",602,"{\n  \"a\": [\n    1,\n    {\n      \"b\": 2\n    }\n  ]\n}","{\"b\":2}","{\"a\":2}","\"proto\"","\"arr\"","{\"x\":1,\"y\":[true]}","[{\"x\":1,\"y\":[true]},{\"z\":\"w\"}]","{\"a\":1}","{\"a\":1}","{\"0\":1,\"1\":2}"]"#
        ]
    );
}

#[test]
fn json_parse_literal_shapes_keep_create_data_property_semantics() {
    // JSON.parse objects allocated with their literal shape keep duplicate-key, index-key, __proto__,
    // wide-object, reviver and inherited-setter behavior.
    let source = r#"
const out = [];
const P = (s, r) => { try { const v = JSON.parse(s, r); out.push(JSON.stringify(v), Object.keys(v ?? {}).join(','), typeof v); } catch (e) { out.push(e.constructor.name); } };
P('{"a":1,"b":"two","c":[1,2,3],"d":{"e":true}}'); P('{"a":1,"a":2,"b":3}'); P('{"2":"b","1":"a","x":1}'); P('{"__proto__":{"p":1},"q":2}');
const pr = JSON.parse('{"__proto__":{"p":1}}'); out.push(Object.getPrototypeOf(pr) === Object.prototype, Object.keys(pr).join(), pr.p === undefined);
let wide = '{' + Array.from({ length: 40 }, (_, i) => `"k${i}":${i}`).join(',') + '}'; P(wide);
P('[{"x":1},{"x":2,"y":3},{"y":4,"x":5}]'); P('{"":1,"é":2,"\\u0041":3}'); P('{"a":{"b":{"c":{"d":[null,true,false,-0,1e300]}}}}');
P('{"a":1,"b":2}', (k, v) => (typeof v === 'number' ? v * 10 : v)); P('{bad}'); P('[1,]'); P('"\\ud800"'); P('  {"s":"x"}  ');
Object.defineProperty(Object.prototype, 'trap', { set(v) { out.push('setter-called'); }, configurable: true });
P('{"trap":1}'); delete Object.prototype.trap;
const a = JSON.parse('{"m":1,"n":2}'), b = JSON.parse('{"m":3,"n":4}'); out.push(Object.keys(a).join() === Object.keys(b).join()); a.z = 1; out.push(JSON.stringify(a), JSON.stringify(b));
print(JSON.stringify(out));
"#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(
        &Engine::specialize(
            source,
            "json_parse_literal_shapes_keep_create_data_property_semantics.js",
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"["{\"a\":1,\"b\":\"two\",\"c\":[1,2,3],\"d\":{\"e\":true}}","a,b,c,d","object","{\"a\":2,\"b\":3}","a,b","object","{\"1\":\"a\",\"2\":\"b\",\"x\":1}","1,2,x","object","{\"__proto__\":{\"p\":1},\"q\":2}","__proto__,q","object",true,"__proto__",true,"{\"k0\":0,\"k1\":1,\"k2\":2,\"k3\":3,\"k4\":4,\"k5\":5,\"k6\":6,\"k7\":7,\"k8\":8,\"k9\":9,\"k10\":10,\"k11\":11,\"k12\":12,\"k13\":13,\"k14\":14,\"k15\":15,\"k16\":16,\"k17\":17,\"k18\":18,\"k19\":19,\"k20\":20,\"k21\":21,\"k22\":22,\"k23\":23,\"k24\":24,\"k25\":25,\"k26\":26,\"k27\":27,\"k28\":28,\"k29\":29,\"k30\":30,\"k31\":31,\"k32\":32,\"k33\":33,\"k34\":34,\"k35\":35,\"k36\":36,\"k37\":37,\"k38\":38,\"k39\":39}","k0,k1,k2,k3,k4,k5,k6,k7,k8,k9,k10,k11,k12,k13,k14,k15,k16,k17,k18,k19,k20,k21,k22,k23,k24,k25,k26,k27,k28,k29,k30,k31,k32,k33,k34,k35,k36,k37,k38,k39","object","[{\"x\":1},{\"x\":2,\"y\":3},{\"y\":4,\"x\":5}]","0,1,2","object","{\"\":1,\"é\":2,\"A\":3}",",é,A","object","{\"a\":{\"b\":{\"c\":{\"d\":[null,true,false,0,1e+300]}}}}","a","object","{\"a\":10,\"b\":20}","a,b","object","SyntaxError","SyntaxError","\"\\ud800\"","0","string","{\"s\":\"x\"}","s","object","{\"trap\":1}","trap","object",true,"{\"m\":1,\"n\":2,\"z\":1}","{\"m\":3,\"n\":4}"]"#
        ]
    );
}

#[test]
fn json_parse_syntax_errors_match_node_messages_and_positions() {
    // Malformed JSON reports V8's messages, positions, line and column, and quoted context, as
    // Node prints them, from byte, UTF-16 and decoded UTF-8 sources.
    let source = r##"
const out = [];
for (const text of ['', ' ', '{', '[1,', '{"a"', '{"a":1', '{"a":1,', '{"a":1 "b":2}', 'x', 'nul', 'tr"', 't1', '1x', '[1 2]', '{a:1}', '"abc', '"a\\x"', '"\\u12g4"', '"\\u12', '"\\é"', '"\\一"', '"a\u0001"', '-', '-01', '1.', '1.e', '1e+', '[1,]', '"\\', 'undefined', 'NaN', '{"a":1}}', 'aaaaaaaaaaaaaaaaaaaaaaaaa', '[1,2,3,4,5,6,7,8,9,10,11,12,tx]', '[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,x]', '{"aaaaaaaaaaaaaaaa":x, "bbbbbbbbbbbbbbbbbbbbbbb":1}', '\r\n[1,\r\n  x]', '\n\n  [1,\n  2 3]', '{"κ":1,"name":"ω" x}', '["ωωωωωωωωωωωωωωωωωωωωω", tru]']) {
  try { JSON.parse(text); out.push('ok'); } catch (e) { out.push(e.constructor.name + ': ' + e.message); }
}
print(JSON.stringify(out));
"##;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(
        &Engine::specialize(
            source,
            "json_parse_syntax_errors_match_node_messages_and_positions.js",
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r##"["SyntaxError: Unexpected end of JSON input","SyntaxError: Unexpected end of JSON input","SyntaxError: Expected property name or '}' in JSON at position 1 (line 1 column 2)","SyntaxError: Unexpected end of JSON input","SyntaxError: Expected ':' after property name in JSON at position 4 (line 1 column 5)","SyntaxError: Expected ',' or '}' after property value in JSON at position 6 (line 1 column 7)","SyntaxError: Expected double-quoted property name in JSON at position 7 (line 1 column 8)","SyntaxError: Expected ',' or '}' after property value in JSON at position 7 (line 1 column 8)","SyntaxError: Unexpected token 'x', \"x\" is not valid JSON","SyntaxError: Unexpected end of JSON input","SyntaxError: Unexpected string in JSON at position 2 (line 1 column 3)","SyntaxError: Unexpected number in JSON at position 1 (line 1 column 2)","SyntaxError: Unexpected non-whitespace character after JSON at position 1 (line 1 column 2)","SyntaxError: Expected ',' or ']' after array element in JSON at position 3 (line 1 column 4)","SyntaxError: Expected property name or '}' in JSON at position 1 (line 1 column 2)","SyntaxError: Unterminated string in JSON at position 4 (line 1 column 5)","SyntaxError: Bad escaped character in JSON at position 3 (line 1 column 4)","SyntaxError: Bad Unicode escape in JSON at position 5 (line 1 column 6)","SyntaxError: Bad Unicode escape in JSON at position 5 (line 1 column 6)","SyntaxError: Bad escaped character in JSON at position 2 (line 1 column 3)","SyntaxError: Unexpected token '一', \"\"\\一\"\" is not valid JSON","SyntaxError: Bad control character in string literal in JSON at position 2 (line 1 column 3)","SyntaxError: No number after minus sign in JSON at position 1 (line 1 column 2)","SyntaxError: Unexpected number in JSON at position 2 (line 1 column 3)","SyntaxError: Unterminated fractional number in JSON at position 2 (line 1 column 3)","SyntaxError: Unterminated fractional number in JSON at position 2 (line 1 column 3)","SyntaxError: Exponent part is missing a number in JSON at position 3 (line 1 column 4)","SyntaxError: Unexpected token ']', \"[1,]\" is not valid JSON","SyntaxError: Unexpected end of JSON input","SyntaxError: \"undefined\" is not valid JSON","SyntaxError: \"NaN\" is not valid JSON","SyntaxError: Unexpected non-whitespace character after JSON at position 7 (line 1 column 8)","SyntaxError: Unexpected token 'a', \"aaaaaaaaaa\"... is not valid JSON","SyntaxError: Unexpected token 'x', ...\"10,11,12,tx]\" is not valid JSON","SyntaxError: Unexpected token 'x', ...\",18,19,20,x]\" is not valid JSON","SyntaxError: Unexpected token 'x', ...\"aaaaaaaa\":x, \"bbbbbb\"... is not valid JSON","SyntaxError: Unexpected token 'x', \"\r\n[1,\r\n  x]\" is not valid JSON","SyntaxError: Expected ',' or ']' after array element in JSON at position 12 (line 4 column 5)","SyntaxError: Expected ',' or '}' after property value in JSON at position 18 (line 1 column 19)","SyntaxError: Unexpected token ']', ...\"ωωωω\", tru]\" is not valid JSON"]"##
        ]
    );
}

#[test]
fn json_raw_json_admits_one_whole_primitive_as_node_does() {
    // JSON.rawJSON takes one primitive spanning the whole text, with no whitespace around it,
    // and reports anything else with Node's messages.
    let source = r##"
const out = [];
for (const text of ['1', '"a"', 'null', '[1]', '1x', '', ' 1', 'tru', '"\\x"', '-']) {
  try { const r = JSON.rawJSON(text); out.push(JSON.stringify({ r }) + ':' + JSON.isRawJSON(r)); } catch (e) { out.push(e.constructor.name + ': ' + e.message); }
}
out.push(JSON.stringify([JSON.rawJSON('12345678901234567890'), JSON.rawJSON('1e400')]));
print(JSON.stringify(out));
"##;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(
        &Engine::specialize(
            source,
            "json_raw_json_admits_one_whole_primitive_as_node_does.js",
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r##"["{\"r\":1}:true","{\"r\":\"a\"}:true","{\"r\":null}:true","SyntaxError: Unexpected token '[', \"[1]\" is not valid JSON","SyntaxError: Invalid value for JSON.rawJSON","SyntaxError: Invalid value for JSON.rawJSON","SyntaxError: Unexpected token ' ', \" 1\" is not valid JSON","SyntaxError: Unexpected end of JSON input","SyntaxError: Bad escaped character in JSON at position 2 (line 1 column 3)","SyntaxError: No number after minus sign in JSON at position 1 (line 1 column 2)","[12345678901234567890,1e400]"]"##
        ]
    );
}

/// The program source of `json_parse_revivers_see_holders_deletions_and_source_text`.
const JSON_PARSE_REVIVERS_SEE_HOLDERS_DELETIONS_AND_SOURCE_TEXT_SOURCE: &str = r##"
const out = [];
const log = [];
const root = JSON.parse('{"a":[1,{"b":2}],"c":"d","e":{"f":null}}', function (k, v) {
  log.push(k + ':' + JSON.stringify(v) + ':' + (Array.isArray(this) ? 'array' : typeof this));
  return k === 'c' ? undefined : k === 'b' ? v * 10 : v;
});
out.push(log.join('|'), JSON.stringify(root));
let holder;
const top = JSON.parse('[1]', function (k, v) { if (k === '') holder = this; return v; });
out.push(Object.keys(holder).join(), holder[''] === top, Object.getPrototypeOf(holder) === Object.prototype);
out.push(JSON.stringify(JSON.parse('{"a":1,"b":2,"c":3}', function (k, v) { if (k === 'a') delete this.b; return v; })));
out.push(JSON.stringify(JSON.parse('{"a":1,"b":2}', function (k, v) { if (k === 'a') this.z = 9; return v; })));
out.push(JSON.stringify(JSON.parse('[1,2,3]', (k, v) => (v === 2 ? undefined : v))));
out.push(JSON.stringify(JSON.parse('[1.0, "x", null, {"a": 1e2}]', (k, v, context) => (context && context.source !== undefined ? context.source : v))));
const proto = JSON.parse('{"__proto__":1}', (k, v) => v);
out.push(Object.keys(proto).join(), Object.getPrototypeOf(proto) === Object.prototype);
out.push(JSON.stringify(JSON.parse('{"a":1,"a":2}', (k, v) => v)));
print(JSON.stringify(out));
"##;

#[test]
fn json_parse_revivers_see_holders_deletions_and_source_text() {
    // A reviver walks in V8's order with its holder as `this`; it may delete or add members,
    // reads each primitive's source text, and stores `__proto__` and repeated keys as data.
    let source = JSON_PARSE_REVIVERS_SEE_HOLDERS_DELETIONS_AND_SOURCE_TEXT_SOURCE;
    let output = run_script_output(
        source,
        "json_parse_revivers_see_holders_deletions_and_source_text.js",
    );
    assert_eq!(
        output.borrow().as_slice(),
        [
            r##"["0:1:array|b:2:object|1:{\"b\":20}:array|a:[1,{\"b\":20}]:object|c:\"d\":object|f:null:object|e:{\"f\":null}:object|:{\"a\":[1,{\"b\":20}],\"e\":{\"f\":null}}:object","{\"a\":[1,{\"b\":20}],\"e\":{\"f\":null}}","",true,true,"{\"a\":1,\"c\":3}","{\"a\":1,\"b\":2,\"z\":9}","[1,null,3]","[\"1.0\",\"\\\"x\\\"\",\"null\",{\"a\":\"1e2\"}]","__proto__",true,"{\"a\":2}"]"##
        ]
    );
}

#[test]
fn json_stringify_writes_maps_sets_and_iterators_as_ordinary_objects() {
    // Their records are families of their own, not object cells; IsArray is false for each.
    let source = "var m = new Map([[1, 2]]); m.x = 1;\n\
         var result = [JSON.stringify(m), JSON.stringify(new Set([1])), JSON.stringify([1].values()),\n\
         JSON.stringify({ a: new Set(), b: [new Map()] })].join('|');";
    assert_eq!(
        global_text(source, "result"),
        r#"{"x":1}|{}|{}|{"a":{},"b":[{}]}"#
    );
}
