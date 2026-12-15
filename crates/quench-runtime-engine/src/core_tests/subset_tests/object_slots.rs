//! Language subset tests: object slots.

use super::*;

#[test]
fn nested_super_initialization_preserves_caller_receivers() {
    let source = r#"
      (() => {
        class Base {}
        class Derived extends Base {}
        const make = () => new Derived();
        class Caller {
          constructor() { this.value = 42; }
          read(reason = make()) { return this.value; }
        }
        print(new Caller().read());
        class Captured extends Base {
          constructor() {
            const read = () => this;
            super();
            print(read() === this);
          }
        }
        new Captured();
      })();
    "#;
    for generic in [false, true] {
        let host = TestHost::default();
        let program = if generic {
            Engine::specialize_unspecialized(source, "nested-super.js")
        } else {
            Engine::specialize(source, "nested-super.js")
        }
        .unwrap();
        Runtime::new(host.clone()).execute(&program).unwrap();
        assert_eq!(*host.lines(), ["42", "true"]);
    }
}

#[test]
fn accessor_pairs_live_in_their_slots() {
    // An accessor with a getter and a setter keeps them in its slot as one pair cell
    // (`SLOT_ACCESSOR_PAIR`), so objects that each define their own pair share a shape; its
    // descriptor, redefinition of either half, conversion to data and back, copies that run
    // the getter, freezing, deletion, inheritance and collection see the same functions.
    let source = r#"
const out = [];
const make = (v) => { let e = v; return { ok: true, get error() { return "g" + e; }, set error(x) { e = x; } }; };
const objects = [];
for (let i = 0; i < 2000; i++) objects.push(make(i));
for (let round = 0; round < 3; round++) out.push(objects[5].error + objects[1999].error);
objects[7].error = "x"; out.push(objects[7].error, objects[8].error);
const d = Object.getOwnPropertyDescriptor(objects[3], "error");
out.push(typeof d.get, typeof d.set, d.enumerable, d.configurable, d.get === Object.getOwnPropertyDescriptor(objects[3], "error").get);
out.push(d.get === Object.getOwnPropertyDescriptor(objects[4], "error").get);
Object.defineProperty(objects[9], "error", { get() { return "redefined"; } });
out.push(objects[9].error); objects[9].error = 5; out.push(objects[9].error);
Object.defineProperty(objects[10], "error", { set(x) { out.push("setter2:" + x); } });
out.push(String(objects[10].error)); objects[10].error = 1;
Object.defineProperty(objects[11], "error", { value: 42, writable: true });
out.push(objects[11].error, JSON.stringify(Object.getOwnPropertyDescriptor(objects[11], "error")));
Object.defineProperty(objects[11], "error", { get() { return "back"; }, set(v) {} });
out.push(objects[11].error);
out.push(JSON.stringify({ ...objects[12] }), JSON.stringify(Object.assign({}, objects[13])), JSON.stringify(objects[14]));
out.push(Object.keys(objects[15]).join(), Object.entries(objects[16]).flat().join());
Object.freeze(objects[17]); objects[17].error = "frozen"; out.push(objects[17].error, Object.isFrozen(objects[17]));
delete objects[18].error; out.push("error" in objects[18], objects[18].error);
const child = Object.create(objects[19]); child.error = "via-proto"; out.push(objects[19].error, Object.hasOwn(child, "error"));
class Box { #v = 1; get v() { return this.#v; } set v(x) { this.#v = x * 2; } }
const boxes = [new Box(), new Box()]; boxes[0].v = 5; out.push(boxes[0].v, boxes[1].v);
let sum = 0; for (const o of objects) sum += String(o.error).length; out.push(sum);
if (typeof gc === "function") gc();
for (let i = 0; i < 2000; i++) objects[i] = make(-i);
out.push(objects[1500].error);
print(out.join("|"));
"#;
    assert_eq!(output(source), ["g5g1999|g5g1999|g5g1999|gx|g8|function|function|true|true|true|false|redefined|redefined|g10|setter2:1|42|{\"value\":42,\"writable\":true,\"enumerable\":true,\"configurable\":true}|back|{\"ok\":true,\"error\":\"g12\"}|{\"ok\":true,\"error\":\"g13\"}|{\"ok\":true,\"error\":\"g14\"}|ok,error|ok,true,error,g16|gfrozen|true|false||gvia-proto|false|10|1|8915|g-1500".to_string()]);
}

#[test]
fn subclasses_sharing_a_parent_constructor_keep_an_add_entry_per_prototype_chain() {
    // Receivers of one shape under different prototypes reach the parent's stores; each
    // chain keeps its own add entry (`FieldAddCacheSet::find_for`), and a setter a later
    // prototype gains still runs for the store it intercepts.
    let source = r#"
class Base { constructor(k, p, e) { this.pos = p; this.end = e; this.kind = k; this.id = 0; this.parent = void 0; } }
class A extends Base { constructor(k, p, e) { super(k, p, e); } a() { return 1; } }
class B extends Base { constructor(k, p, e) { super(k, p, e); } b() { return 2; } b2() {} }
class C extends Base { constructor(k, p, e) { super(k, p, e); } }
let s = 0, keys = "";
for (let i = 0; i < 3000; i++) {
  const o = i % 3 === 0 ? new A(i, 1, 2) : i % 3 === 1 ? new B(i, 3, 4) : new C(i, 5, 6);
  s += o.pos + o.end + o.kind + (o.a ? o.a() : 0) + (o.b ? o.b() : 0);
  if (i < 3) keys += Object.keys(o).join(",") + ":" + Object.getPrototypeOf(o).constructor.name + ";";
}
// A prototype that gains a setter for a later field must see the store run it.
let seen = 0;
Object.defineProperty(B.prototype, "id", { set(v) { seen++; }, configurable: true });
const late = new B(1, 2, 3);
print(s + " " + keys + " " + seen + " " + Object.keys(late).join(","));
"#;
    assert_eq!(
        output(source),
        [
            "4522500 pos,end,kind,id,parent:A;pos,end,kind,id,parent:B;pos,end,kind,id,parent:C; 1 pos,end,kind,parent"
        ]
    );
}

#[test]
fn nested_reads_past_their_primary_entries_keep_their_values() {
    // A nested `GetField` whose steps miss their primary own entries reads the polymorphic
    // entries and a string's own `length` (`nested_polymorphic_value_in_lane`): strings of
    // astral and accented code points, arrays and an object with its own `length`, a middle
    // step over many shapes, an inherited one, then a getter installed on its prototype and
    // a primitive in its place. Node 26 prints the same. A semantics check: the iteration
    // build's lane does not reach these sites, which the release build's reads do.
    let source = r#"
(function () {
const out = [];
function P(input) { this.input = input; this.pos = 0; }
P.prototype.len = function () { return this.input.length; };
P.prototype.kind = function () { return this.node.type.label; };
const inputs = ["abc", "", "héllo", "😀x", [1, 2, 3], { length: 7 }, "z".repeat(40)];
let total = 0;
for (let round = 0; round < 300; round++) for (const input of inputs) total += new P(input).len();
out.push(total);
// Nested reads over many node shapes, then a shape whose middle step changes.
const shapes = [];
for (let k = 0; k < 12; k++) { const o = { type: { label: "t" + k } }; o["extra" + k] = k; shapes.push(o); }
let labels = "";
for (let round = 0; round < 200; round++) for (const node of shapes) { const p = new P("x"); p.node = node; labels = p.kind(); }
out.push(labels);
const proto = { label: "inherited" };
const node = { type: Object.create(proto) };
for (let round = 0; round < 50; round++) { const p = new P("x"); p.node = node; labels = p.kind(); }
out.push(labels);
Object.defineProperty(proto, "label", { get() { return "getter"; } });
const p = new P("x"); p.node = node; out.push(p.kind());
node.type = "str"; out.push(String(p.kind()));
print(out.join(" "));
})();
"#;
    assert_eq!(output(source), ["18300 t11 inherited getter undefined"]);
}

#[test]
fn polymorphic_stores_through_record_hints_keep_their_semantics() {
    // A polymorphic own-field store tests its record's hint, the own entry its last hit named
    // (`Vm::hinted_own_field_store_hit`), before the site's entries: receivers of ten shapes,
    // then a frozen one, an own accessor in the field's place, a prototype setter and a
    // receiver gone to dictionary storage. Node 26 prints the same.
    let source = r#"
(function () {
const out = [];
function P(k) { this.pos = 0; this["f" + k] = k; }
P.prototype.step = function (v) { this.pos = v; return this.pos; };
const ps = [];
for (let k = 0; k < 10; k++) ps.push(new P(k));
let sum = 0;
for (let round = 0; round < 300; round++) for (const p of ps) sum += p.step(round);
out.push(sum);
const frozen = new P(3); Object.freeze(frozen);
out.push(frozen.step(9), frozen.pos);
const same = new P(3); same.step(5); out.push(same.pos);
Object.defineProperty(same, "pos", { get() { return "g"; }, set(v) { out.push("set" + v); }, configurable: true });
same.step(7); out.push(same.pos);
const viaProto = Object.create({ set pos(v) { out.push("proto" + v); } });
P.prototype.step.call(viaProto, 4);
const big = new P(4); for (let i = 0; i < 40; i++) big["x" + i] = i; delete big.x3; out.push(big.step(11), big.pos);
print(out.join(" "));
})();
"#;
    assert_eq!(output(source), ["448500 0 0 5 set7 g proto4 11 11"]);
}

fn source_literal_of_forwarding_constructors_keep_their_initializers_constant_fields()
-> &'static str {
    (r#"
(function () {
var Class = { create: function() { return function() { this.initialize.apply(this, arguments); }; } };
function A(x) { this.x = x; }
var B = Class.create();
B.prototype = { initialize: function(x) { this.y = x + 1; } };
var C = Class.create();
C.prototype = { initialize: function(x) { this.z = (x ? x : 4); this.w = 1; } };
function make(K, v) { return new K(v); }
var out = [];
for (var i = 0; i < 3000; i++) { var a = new (i % 3 == 0 ? A : i % 3 == 1 ? B : C)(i % 7); if (i > 2990) out.push(JSON.stringify(a)); }
for (var i = 0; i < 3000; i++) { var k = [A, B, C][i % 3]; var o = new k(i % 5); if (i > 2990) out.push(JSON.stringify(o)); }
for (var i = 0; i < 3000; i++) { var o = make([A, B, C][i % 3], i % 5); if (i > 2990) out.push(JSON.stringify(o)); }
var o1; for (var i = 0; i < 3000; i++) { o1 = new A(i); } for (var i = 0; i < 3000; i++) { var K = i < 1500 ? A : (i < 2000 ? B : C); var o2 = new K(i % 4); if (i % 500 == 499) out.push(JSON.stringify(o2)); }
print(out.join('\n'));
})();
"#) as _
}

/// The lines `forwarding_constructors_keep_their_initializers_constant_fields` prints.
const FORWARDING_CONSTRUCTOR_OUTPUT: &str = r##"{"x":2}
{"y":4}
{"z":4,"w":1}
{"x":5}
{"y":7}
{"z":4,"w":1}
{"x":1}
{"y":3}
{"z":3,"w":1}
{"x":1}
{"y":3}
{"z":3,"w":1}
{"x":4}
{"y":1}
{"z":1,"w":1}
{"x":2}
{"y":4}
{"z":4,"w":1}
{"x":1}
{"y":3}
{"z":3,"w":1}
{"x":4}
{"y":1}
{"z":1,"w":1}
{"x":2}
{"y":4}
{"z":4,"w":1}
{"x":3}
{"x":3}
{"x":3}
{"y":4}
{"z":3,"w":1}
{"z":3,"w":1}"##;

#[test]
fn forwarding_constructors_keep_their_initializers_constant_fields() {
    // Two closures of one forwarding constructor (`this.initialize.apply(this, arguments)`)
    // whose initializers differ: the plan a forwarded construction records keeps which of
    // its fields are constants (`record_forwarded_fields_in_lane`), so C's `this.w = 1` stays 1
    // beside a defaulted parameter field. In a function, whose loops run in the lane. Node
    // prints the same.
    let source =
        source_literal_of_forwarding_constructors_keep_their_initializers_constant_fields();
    assert_eq!(output(source).join("\n"), FORWARDING_CONSTRUCTOR_OUTPUT);
}

#[test]
fn forwarded_fields_follow_the_initializer_across_storage_classes() {
    // Warm an arena-backed plan, replace the initializer, then warm an inline plan.
    let source = r#"
(function () {
    function Box() { this.initialize.apply(this, arguments); }
    Box.prototype.initialize = function(x) { this.a = x; this.b = 7; this.c = x + 1; };
    function make() {
        var result;
        for (var i = 0; i < 3000; ++i) result = new Box(i);
        print(JSON.stringify(result));
    }
    make();
    Box.prototype.initialize = function(x) { this.d = x; };
    make();
})();
"#;
    assert_eq!(
        output(source),
        [r#"{"a":2999,"b":7,"c":3000}"#, r#"{"d":2999}"#]
    );
}

#[test]
fn strict_compares_against_heap_constants_keep_their_results() {
    // A lane strict (in)equality against a string or BigInt constant
    // (`lane_jump_strict_constant_false`) is identity or equal contents: `typeof` names
    // against built strings of the same text, one-unit and empty strings, composed and
    // decomposed text, BigInts of equal value and values of other types. Node 26 prints the
    // same.
    let source = r#"
(function () {
const values = [1, "1", "number", "num" + "ber", ["str", "ing"].join(""), "string", undefined, null, 1n, 10n ** 20n, Symbol.iterator, {}, "/", "a/".slice(1), "", "é", "é".normalize(), true];
const counts = [0, 0, 0, 0, 0, 0, 0];
for (let r = 0; r < 200; r++) {
  for (const v of values) {
    if (v === "number") counts[0]++;
    if (typeof v === "number") counts[1]++;
    if (v !== "string") counts[2]++;
    if (v === "/") counts[3]++;
    if (v === 100000000000000000000n) counts[4]++;
    if (v === "é") counts[5]++;
    if (typeof v !== "bigint" && v !== "") counts[6]++;
  }
}
print(counts.join(" "));
})();
"#;
    assert_eq!(output(source), ["400 200 3200 400 200 400 3000"]);
}

#[test]
fn own_field_stores_into_slot_cells_keep_their_semantics() {
    // An own-field store into an object without a record (a RegExp's `lastIndex`, a Map's,
    // a Date's or a function's property) takes the own store's cell path
    // (`Heap::cell_property_set_exact`): reference and primitive values, a non-writable
    // `lastIndex` in strict code, frozen and non-extensible receivers, a shape changed by a
    // delete and many fresh RegExps. Node 26 prints the same.
    let source = r#"
(function () {
"use strict";
const out = [];
function put(o, v) { o.lastIndex = v; return o.lastIndex; }
function tag(o, v) { o.tag = v; return o.tag; }
const re = /a/g;
let s = 0; for (let i = 0; i < 300; i++) s += put(re, i); out.push(s);
out.push(put(re, "x"), typeof put(re, {}), put(re, 7));
Object.defineProperty(re, "lastIndex", { writable: false });
let e = ""; try { put(re, 9); } catch (x) { e = x.constructor.name; } out.push(e, re.lastIndex);
const m = new Map(); m.tag = 0; const d = new Date(0); d.tag = 0; const f = function () {}; f.tag = 0;
let t = 0; for (let i = 0; i < 300; i++) t += tag(m, i) + tag(d, 1) + tag(f, 2); out.push(t);
Object.freeze(m); let e2 = ""; try { tag(m, 5); } catch (x) { e2 = x.constructor.name; } out.push(e2, m.tag);
const r2 = /b/y; Object.preventExtensions(r2); out.push(put(r2, 3));
const r3 = /c/; r3.extra = 1; delete r3.extra; out.push(put(r3, 4), Object.keys(r3).join());
const big = []; for (let i = 0; i < 300; i++) { const r = new RegExp("q"); big.push(put(r, { i })); } out.push(big[299].i);
out.push(JSON.stringify(Object.getOwnPropertyDescriptor(re, "lastIndex")));
print(out.join(" "));
})();
"#;
    assert_eq!(
        output(source),
        [
            "44850 x object 7 TypeError 7 45750 TypeError 299 3 4  299 {\"value\":7,\"writable\":false,\"enumerable\":false,\"configurable\":false}"
        ]
    );
}

#[test]
fn array_patterns_read_elements_directly_only_while_no_step_is_observable() {
    let source = r#"
      let out = [];
      function t(name, f) { try { out.push(name + "=" + JSON.stringify(f())); } catch (e) { out.push(name + "!" + e.constructor.name); } }
      for (let round = 0; round < 3; round++) {
        t("basic", () => { const [a, b] = [1, 2]; return [a, b]; });
        t("short", () => { const [a, b, c] = [1, 2]; return [a, b, c]; });
        t("elision", () => { const [, b] = [1, 2, 3]; return b; });
        t("self", () => { var a = [1, 2], b; [a, b] = a; return [a, b]; });
        t("swap", () => { let x = 1, y = 2; [x, y] = [y, x]; return [x, y]; });
        t("hole", () => { const [a, b] = [1, , 3]; return [a, b]; });
        t("str", () => { const [a, b] = "hi"; return [a, b]; });
        t("closeObserved", () => { let log = []; const p = Object.getPrototypeOf([][Symbol.iterator]()); p.return = function () { log.push("ret"); return {}; }; const [a] = [1, 2]; delete p.return; return [a, log]; });
        t("iterPatched", () => { const save = Array.prototype[Symbol.iterator]; Array.prototype[Symbol.iterator] = function* () { yield 9; }; const [a, b] = [1, 2]; Array.prototype[Symbol.iterator] = save; return [a, b]; });
        t("constAssign", () => { const c = 1; let r; try { [r, c] = [2, 3]; } catch (e) { return [r, e.constructor.name]; } });
        t("ownIter", () => { const arr = [1, 2]; arr[Symbol.iterator] = function* () { yield 7; }; const [a, b] = arr; return [a, b]; });
        t("loop", () => { let a = 0, b = 1; for (let i = 0; i < 10; i++) [a, b] = [b, a + b]; return a; });
        t("protoReturn", () => { let n = 0; Object.defineProperty(Object.prototype, "return", { get() { n++; return undefined; }, configurable: true }); const [a] = [1, 2]; delete Object.prototype.return; return [a, n]; });
      }
      console.log(out.slice(0, 13).join("|"));
      console.log(String(out.slice(13, 26).join("|") === out.slice(0, 13).join("|") && out.slice(26).join("|") === out.slice(0, 13).join("|")));
    "#;
    assert_eq!(output(source), vec![
        r#"basic=[1,2]|short=[1,2,null]|elision=2|self=[1,2]|swap=[2,1]|hole=[1,null]|str=["h","i"]|closeObserved=[1,["ret"]]|iterPatched=[9,null]|constAssign=[2,"TypeError"]|ownIter=[7,null]|loop=55|protoReturn=[1,1]"#.to_string(),
        "true".to_string(),
    ]);
}
