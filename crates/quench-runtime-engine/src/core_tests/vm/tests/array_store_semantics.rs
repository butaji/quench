//! VM regressions: array store semantics.

use super::*;

#[test]
fn push_and_splice_growth_reaches_inherited_setters_and_proxy_traps() {
    // Indices that `push` and `splice` grow into are [[Set]] on the receiver: a proxy or an
    // index setter on the prototype chain answers them however the setter was defined, and a
    // setter later replaced by data no longer does.
    let source = "var seen = [];\n\
         var proxy = new Proxy(Object.create(Array.prototype), { set: function (t, k, v) { seen.push('trap' + k + v); return true; } });\n\
         var literal = Object.setPrototypeOf({ set 2(v) { seen.push('literal' + v); } }, Array.prototype);\n\
         var legacy = Object.create(Array.prototype); legacy.__defineSetter__('1', function (v) { seen.push('legacy' + v); });\n\
         var replaced = Object.create(Array.prototype, { 1: { set: function () { seen.push('never'); }, configurable: true } });\n\
         Object.defineProperty(replaced, 1, { value: 0, writable: true, configurable: true });\n\
         function on(proto) { var a = [0]; Object.setPrototypeOf(a, proto); return a; }\n\
         var a = on(proxy), b = on(proxy), c = on(literal), d = on(legacy), e = on(replaced);\n\
         a.push('p'); b.splice(1, 0, 's'); c.push('x', 'y'); d.splice(0, 1, 'u', 'v'); e.push('w');\n\
         var result = [seen.join(), Object.keys(a).join(), Object.keys(b).join(), Object.keys(c).join(), Object.keys(d).join(), e.join()].join('|');";
    assert_eq!(
        global_text(source, "result"),
        "trap1p,trap1s,literaly,legacyv|0|0|0,1|0|0,w"
    );
}

#[test]
fn array_index_stores_respect_inherited_read_only_properties() {
    // OrdinarySet: an index the receiver lacks fails when a prototype holds it read-only,
    // whether defined so, frozen (array or object) or a String wrapper's character, and
    // `push`/`splice` throw. A writable inherited element is shadowed by an own one.
    let source = "var out = [];\n\
         var readOnly = Object.create(Array.prototype); Object.defineProperty(readOnly, 1, { value: 'r' });\n\
         var protos = [readOnly, Object.setPrototypeOf(Object.freeze(['a', 'b']), Array.prototype), Object.freeze(Object.setPrototypeOf({ 1: 'o' }, Array.prototype)), Object.setPrototypeOf(new String('ab'), Array.prototype), Object.setPrototypeOf({ 1: 'w' }, Array.prototype)];\n\
         var ops = [function (a) { 'use strict'; a[1] = 'v'; }, function (a) { 'use strict'; Object.create(a)['1'] = 'v'; }, function (a) { a[1] = 'v'; }, function (a) { a['1'] = 'v'; }, function (a) { a.push('v'); }, function (a) { a.splice(1, 0, 'v'); }, function (a) { Object.create(a)[1] = 'v'; }];\n\
         protos.forEach(function (proto) {\n\
           out.push(ops.map(function (op) {\n\
             var a = [0]; Object.setPrototypeOf(a, proto);\n\
             try { (function () { 'use strict'; op(a); })(); return Object.keys(a).join(''); } catch (e) { return e.name[0]; }\n\
           }).join(','));\n\
           var sloppy = [0]; Object.setPrototypeOf(sloppy, proto); sloppy[1] = 'v';\n\
           out.push(Object.keys(sloppy).join(''));\n\
         });\n\
         var result = out.join('|');";
    assert_eq!(
        global_text(source, "result"),
        "T,T,0,0,T,T,0|0|T,T,0,0,T,T,0|0|T,T,0,0,T,T,0|0|T,T,0,0,T,T,0|0|01,0,01,01,01,01,0|01"
    );
}

#[test]
fn array_create_results_follow_species_changes_after_the_proof() {
    let source = r#"
function check(actual, expected, label) { if (JSON.stringify(actual) !== JSON.stringify(expected)) throw Error(label + ': ' + JSON.stringify(actual)); }
for (let round = 0; round < 3; round++) {
  check([1, , 3].map((x) => x * 2), [2, null, 6], 'holes stay holes');
  check(Object.keys([1, , 3].map((x) => x)), ['0', '2'], 'hole keys');
  check([1, 2, 3, 4].filter((x) => x % 2), [1, 3], 'filter');
}
const own = [1, 2]; own.constructor = { [Symbol.species]: function Own(n) { this.own = n; } };
check(own.map((x) => x), { 0: 1, 1: 2, own: 2 }, 'own constructor');
const saved = Array.prototype.constructor;
Array.prototype.constructor = { [Symbol.species]: function Proto(n) { this.proto = n; } };
check([5].map((x) => x), { 0: 5, proto: 1 }, 'prototype constructor replaced in place');
check([5].filter(() => true), { 0: 5, proto: 0 }, 'filter species');
Array.prototype.constructor = saved;
check([5].map((x) => x), [5], 'restored');
const species = Object.getOwnPropertyDescriptor(Array, Symbol.species);
Object.defineProperty(Array, Symbol.species, { get() { return function Got(n) { this.got = n; }; }, configurable: true });
check([5].map((x) => x), { 0: 5, got: 1 }, 'species getter replaced');
Object.defineProperty(Array, Symbol.species, species);
const shrinking = [1, 2, 3, 4];
check(shrinking.map((x, i) => { if (i === 0) shrinking.length = 2; return x; }), [1, 2, null, null], 'receiver shrinks');
const kept = [];
for (let i = 0; i < 2000; i++) kept.push({ i });
const mapped = kept.map((o) => ({ o, pad: new Array(8).fill(o.i) }));
if (mapped[1999].o.i !== 1999 || mapped.length !== 2000) throw Error('values stored across collections');
"#;
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let program = compile(source, "array-create-species.js").unwrap();
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}

#[test]
fn literal_index_stores_only_cache_named_slots() {
    let source = r#"
        function store(a, n) {
            a["4294967294"] = n;
            a["4294967295"] = n + 1;
            a["01"] = n + 2;
            return [a.length, a[4294967294], a["4294967295"], a["01"], a[1]].join();
        }
        var result = store([0, 1], 10) + "|" + store([2, 3], 20);
    "#;
    assert_eq!(
        global_text(source, "result"),
        "4294967295,10,11,12,1|4294967295,20,21,22,3"
    );
}

#[test]
fn cached_appends_keep_class_fields_separate_from_elements() {
    let source = r#"
        class Row extends Array {
            left = 3;
            middle = { x: 5 };
            right = 7;
            extra = 9;
        }
        function extend(row, value) {
            row.last = value;
            return [row.left, row.middle.x, row.right, row.extra, row.last, row[0], row.length].join();
        }
        var result = "ok";
        for (let i = 0; i < 20; ++i) {
            const row = new Row(11, 13);
            if (extend(row, i) !== "3,5,7,9," + i + ",11,2") throw Error("initial store");
            delete row.middle;
            Object.defineProperty(row, "middle", { value: { x: 17 } });
            delete row.last;
            if (extend(row, i + 1) !== "3,17,7,9," + (i + 1) + ",11,2") throw Error("re-add");
        }
    "#;
    assert_eq!(global_text(source, "result"), "ok");
}
