//! VM regressions: array store semantics.

use super::*;

#[test]
fn array_definitions_reuse_accessor_slots_and_allow_frozen_same_values() {
    let source = r#"
      for(const index of [0,100000]) {
        const array=[];let reads=0;
        Object.defineProperty(array,index,{get(){reads++;return 7},configurable:true,enumerable:true});
        Object.preventExtensions(array);
        Object.defineProperty(array,index,{value:42,writable:true});
        if(array[index]!==42||reads!==0)throw Error('accessor conversion');
        Object.freeze(array);
        if(!Reflect.defineProperty(array,index,{value:42}))throw Error('compatible frozen value');
        if(Reflect.defineProperty(array,index,{value:43}))throw Error('incompatible frozen value');
        if(Reflect.set(array,index,42)||Reflect.set(array,index,43))throw Error('frozen assignment');
        const descriptor=Object.getOwnPropertyDescriptor(array,index);
        if(descriptor.value!==42||descriptor.writable||descriptor.configurable||!descriptor.enumerable)throw Error('frozen descriptor');
      }
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "array-definition-integrity.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "array-definition-integrity.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}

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

/// The `source` text of `array_fill_stores_plainly_only_where_no_prototype_claims_the_index`.
const ARRAY_FILL_STORES_PLAINLY_ONLY_WHERE_NO_PROTOTYPE_CLAIMS_THE_INDEX_SOURCE: &str = r#"
      const check = (actual, expected, label) => { if (actual !== expected) throw Error(label + ': ' + actual); };
      check(Array(5).fill(7).join(), '7,7,7,7,7', 'holes');
      check([1, 2, 3, 4].fill(0, 1, -1).join(), '1,0,0,4', 'range');
      const seen = [];
      const proto = Object.create(Array.prototype);
      Object.defineProperty(proto, 2, { set(value) { seen.push(value); }, configurable: true });
      const holed = Object.setPrototypeOf([1, , , 4], proto);
      holed.fill(9);
      check(seen.join(), '9', 'inherited setter');
      check(Object.keys(holed).join(), '0,1,3', 'setter index stays a hole');
      Object.prototype[1] = 'shared';
      Object.defineProperty(Object.prototype, 1, { value: 'readonly', writable: false, configurable: true });
      const blocked = Array(3);
      let blockedThrew = false;
      try { blocked.fill(5); } catch (e) { blockedThrew = e instanceof TypeError; }
      check(blockedThrew, true, 'read-only inherited index throws');
      check(blocked.hasOwnProperty(1), false, 'read-only inherited index stays a hole');
      check(blocked[0], 5, 'indices before it store');
      delete Object.prototype[1];
      let threw = false;
      try { Object.freeze([1, 2]).fill(0); } catch (e) { threw = e instanceof TypeError; }
      check(threw, true, 'frozen');
      threw = false;
      try { Object.seal(Array(2)).fill(0); } catch (e) { threw = e instanceof TypeError; }
      check(threw, true, 'sealed holes');
      check(Object.seal([1, 2]).fill(3).join(), '3,3', 'sealed present');
      check(Array.prototype.fill.call({ length: 2 }, 1)[1], 1, 'array-like');
    "#;

#[test]
fn array_fill_stores_plainly_only_where_no_prototype_claims_the_index() {
    let source = ARRAY_FILL_STORES_PLAINLY_ONLY_WHERE_NO_PROTOTYPE_CLAIMS_THE_INDEX_SOURCE;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "array-fill.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "array-fill.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}

#[test]
fn array_holes_follow_prototype_chain_mutations() {
    // Hole reads and stores consult a proof that the chain holds no index
    // (`chain_holds_no_index`); every mutation below must retire or bypass it. Expected
    // output is Node's (v22).
    let source = r#"
// Oracle: holes read through prototype chains under mutation.
const out = [];
const a = new Array(4); out.push(a[1]);
Array.prototype[1] = "proto1"; out.push(a[1]); delete Array.prototype[1]; out.push(a[1]);
Object.prototype[2] = "obj2"; out.push(a[2]); delete Object.prototype[2]; out.push(a[2]);
Object.defineProperty(Array.prototype, 3, { get() { return "getter3"; }, configurable: true }); out.push(a[3]);
a[3] = "set3"; out.push(a[3], Object.getOwnPropertyDescriptor(a, 3) === undefined);
delete Array.prototype[3]; out.push(a[3]);
Object.defineProperty(Object.prototype, 0, { set(v) { out.push("setter0:" + v); }, configurable: true });
const b = new Array(2); b[0] = "x"; out.push(b.hasOwnProperty(0)); delete Object.prototype[0];
b[0] = "y"; out.push(b[0]);
Object.defineProperty(Array.prototype, 1, { value: "ro", writable: false, configurable: true });
const c = []; c.length = 3; c[1] = "w"; out.push(c[1], c.hasOwnProperty(1)); delete Array.prototype[1];
Array.prototype.length = 0; Array.prototype.push("pushed"); out.push(new Array(3)[0]); Array.prototype.length = 0;
out.push(new Array(3)[0]);
const p = new Proxy({}, { get(t, k) { return "proxy:" + String(k); } });
const d = new Array(2); Object.setPrototypeOf(d, p); out.push(d[1]);
Object.setPrototypeOf(d, Array.prototype); out.push(d[1]);
const sp = []; sp[100000] = 1; const e = new Array(5); Object.setPrototypeOf(e, sp); out.push(e[100000], e[4]);
for (let i = 0; i < 3; i++) { const f = new Array(3); out.push(f[i]); if (i === 0) Array.prototype[1] = "late"; }
delete Array.prototype[1];
print(JSON.stringify(out));
"#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "array-holes.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"[null,"proto1",null,"obj2",null,"getter3","getter3",true,null,"setter0:x",false,"y","ro",false,"pushed",null,"proxy:1",null,1,null,null,"late",null]"#
        ]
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
