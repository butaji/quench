//! VM regressions: inherited and accessor caches.

use super::*;

#[test]
fn inherited_reads_follow_their_hint_and_the_prototype_values() {
    // An inherited read's record keeps the entry that last answered it as its hint, and the
    // entry its answer while no prototype changes (`Vm::inherited_hint_operands`):
    // instances of sibling and nested subclasses reading one site, a method replaced on the
    // base prototype, shadowed on an intermediate one and deleted again, and a receiver moved
    // to another prototype each read the method the receiver in hand inherits. Expected value
    // is Node's (v26).
    let source = r#"
      class A { m() { return 1; } }
      class B extends A {}
      class C extends B { constructor() { super(); this.c = 1; } }
      class D extends B { constructor() { super(); this.d = 1; this.e = 2; } }
      class E extends C {}
      var c = new C(), d = new D(), e = new E();
      function read(o) { var f = o.m; return f.call(o); }
      var s = 0, i;
      for (i = 0; i < 300; i++) s += read(c);
      for (i = 0; i < 300; i++) s += read(i & 1 ? c : d);
      for (i = 0; i < 300; i++) s += read(i % 3 === 0 ? e : i % 3 === 1 ? d : c);
      A.prototype.m = function () { return 10; };
      for (i = 0; i < 300; i++) s += read(i & 1 ? c : d);
      B.prototype.m = function () { return 100; };
      for (i = 0; i < 300; i++) s += read(i & 1 ? e : d);
      delete B.prototype.m;
      for (i = 0; i < 300; i++) s += read(i & 1 ? c : e);
      var moved = new C();
      Object.setPrototypeOf(moved, { m() { return 1000; } });
      for (i = 0; i < 300; i++) s += read(i & 1 ? moved : c);
      A.prototype.m = function () { return 7; };
      for (i = 0; i < 300; i++) s += read(i % 3 === 0 ? e : i % 3 === 1 ? d : c);
      print(String(s));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "inherited-read-hints.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["190500"]);
}

/// The `source` text of `symbol_keyed_reads_follow_shapes_prototypes_and_redefinitions`.
const SYMBOL_KEYED_READS_FOLLOW_SHAPES_PROTOTYPES_AND_REDEFINITIONS_SOURCE: &str = r#"
const k = Symbol('k'), m = Symbol('m');
const out = [];
function read(o, key) { let r; for (let i = 0; i < 4; i++) r = o[key]; return r; }
// own data, then delete and re-add
const a = { [k]: 1 };
out.push(read(a, k)); delete a[k]; out.push(read(a, k)); a[k] = 2; out.push(read(a, k));
// inherited through two prototypes, then a holder change, a shadow, a delete
const base = { [k]: 'base' }; const mid = Object.create(base); const obj = Object.create(mid);
out.push(read(obj, k)); base[k] = 'base2'; out.push(read(obj, k));
mid[k] = 'mid'; out.push(read(obj, k)); delete mid[k]; out.push(read(obj, k));
// absent, then added on a prototype
const p2 = {}; const o2 = Object.create(p2);
out.push(String(read(o2, m))); p2[m] = 'added'; out.push(read(o2, m));
Object.prototype[m] = 'top'; const o3 = {}; out.push(read(o3, m)); delete Object.prototype[m]; out.push(String(read(o3, m)));
// holder turned accessor
const h = { [k]: 'data' }; const o4 = Object.create(h); out.push(read(o4, k));
let calls = 0; Object.defineProperty(h, k, { get() { calls++; return this === o4 ? 'getter-this' : 'bad'; }, configurable: true });
out.push(read(o4, k), calls);
// receiver's prototype replaced
const pa = { [k]: 'pa' }, pb = { [k]: 'pb' }; const o5 = Object.create(pa); out.push(read(o5, k));
Object.setPrototypeOf(o5, pb); out.push(read(o5, k));
// two receivers of one shape with different prototypes
const q1 = Object.create(pa), q2 = Object.create(pb); out.push(read(q1, k), read(q2, k), read(q1, k));
// own accessor and non-writable own
const o6 = { get [k]() { return 'own-get'; } }; out.push(read(o6, k));
const o7 = {}; Object.defineProperty(o7, k, { value: 'ro', writable: false }); out.push(read(o7, k));
// class instance fields and prototype methods
class C { [k] = 'field'; [m]() { return 'method'; } }
class D extends C {}
const d = new D(); out.push(read(d, k), read(d, m).call(d));
C.prototype[m] = function () { return 'replaced'; }; out.push(read(d, m).call(d));
// symbol on a function, an array and a primitive wrapper
function f() {} f[k] = 'fn'; out.push(read(f, k));
const arr = [1]; arr[k] = 'arr'; out.push(read(arr, k), typeof read(arr, Symbol.iterator));
out.push(typeof read('s', Symbol.iterator), read(Object('s'), Symbol.toStringTag) === undefined);
// Proxy on the chain
const px = new Proxy({}, { get(t, key, r) { return key === k ? 'proxy' : undefined; } });
const o8 = Object.create(px); out.push(read(o8, k));
// many shapes through one site
const many = []; for (let i = 0; i < 40; i++) { const o = { ['x' + i]: i, [k]: i }; many.push(o); }
let sum = 0; for (let j = 0; j < 3; j++) for (const o of many) sum += o[k]; out.push(sum);
// collection in between
const keep = { [k]: 'kept' }; out.push(read(keep, k)); for (let i = 0; i < 200000; i++) ({ i }); out.push(read(keep, k));
print(JSON.stringify(out));
"#;

#[test]
fn symbol_keyed_reads_follow_shapes_prototypes_and_redefinitions() {
    // Symbol-keyed reads answered from proofs (`symbol_load_proofs`) see deletes, shadows,
    // prototype changes, accessors, proxies, many shapes and collections as the walk does.
    let source = SYMBOL_KEYED_READS_FOLLOW_SHAPES_PROTOTYPES_AND_REDEFINITIONS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "symbol-loads.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"[1,null,2,"base","base2","mid","base2","undefined","added","top","undefined","data","getter-this",4,"pa","pb","pa","pb","pa","own-get","ro","field","method","replaced","fn","arr","function","function",true,"proxy",2340,"kept","kept"]"#
        ]
    );
}

/// The `source` text of `inherited_getters_run_in_loop_and_follow_redefinitions`.
const INHERITED_GETTERS_RUN_IN_LOOP_AND_FOLLOW_REDEFINITIONS_SOURCE: &str = r#"
const k = Symbol('k');
const out = [];
function read(o) { let r; for (let i = 0; i < 4; i++) r = o.v; return r; }
function readK(o) { let r; for (let i = 0; i < 4; i++) r = o[k]; return r; }
let calls = 0;
class Base { get v() { calls++; return 'base:' + this.tag; } get [k]() { calls++; return 'kbase:' + this.tag; } }
class Mid extends Base {}
class Leaf extends Mid { constructor() { super(); this.tag = 'leaf'; } }
const l = new Leaf();
out.push(read(l), readK(l), calls);
// a getter that throws, observed by the caller
class T { get v() { throw new Error('boom'); } get [k]() { throw new Error('kboom'); } }
class T2 extends T {}
const t = new T2();
try { read(t); } catch (e) { out.push(e.message); }
try { readK(t); } catch (e) { out.push(e.message); }
// redefine on the middle of the chain: data shadows the getter
Object.defineProperty(Mid.prototype, 'v', { value: 'mid-data', configurable: true, writable: true });
Mid.prototype[k] = 'kmid-data';
out.push(read(l), readK(l));
delete Mid.prototype.v; delete Mid.prototype[k];
out.push(read(l), readK(l));
// replace the getter itself
Object.defineProperty(Base.prototype, 'v', { get() { return 'new:' + this.tag; }, configurable: true });
Object.defineProperty(Base.prototype, k, { get() { return 'knew:' + this.tag; }, configurable: true });
out.push(read(l), readK(l));
// own data on the receiver shadows
l.v = 'own'; out.push(read(l));
const l2 = new Leaf(); Object.defineProperty(l2, k, { value: 'kown' }); out.push(readK(l2));
// getter returning arguments.length and this identity; native getters
class A { get v() { return [arguments.length, this === a2]; } }
class B extends A {}
const a2 = new B(); out.push(JSON.stringify(read(a2)));
const m = new (class extends Map {})([[1, 2]]); let s; for (let i = 0; i < 4; i++) s = m.size; out.push(s);
// a bound getter and a generator-free async-free getter of another realm-like proto
const bound = Object.create(Object.create({ get v() { return 'plain:' + (this === bound); } }));
out.push(read(bound));
// deep chain (six links)
let proto = { get v() { return 'deep'; } };
for (let i = 0; i < 6; i++) proto = Object.create(proto);
out.push(read(proto));
print(JSON.stringify(out));
"#;

#[test]
fn inherited_getters_run_in_loop_and_follow_redefinitions() {
    // Getters found prototypes above the receiver, by name or symbol, run as in-loop frames
    // with the receiver as `this`; throws, shadowing, redefinition and deep chains keep the
    // results of the ordinary [[Get]].
    let source = INHERITED_GETTERS_RUN_IN_LOOP_AND_FOLLOW_REDEFINITIONS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "inherited-getters.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"["base:leaf","kbase:leaf",8,"boom","kboom","mid-data","kbase:leaf","base:leaf","kbase:leaf","new:leaf","knew:leaf","new:leaf","kown","[0,true]",1,"plain:true","deep"]"#
        ]
    );
}

#[test]
fn absent_index_reads_of_ordinary_objects_still_see_every_holder_on_the_chain() {
    let source = r#"
      const check = (actual, expected, label) => { if (actual !== expected) throw Error(label + ': ' + actual); };
      const plain = { length: 3 };
      for (let i = 0; i < 3; i++) check(plain[i], undefined, 'plain miss');
      check(Array.from(plain, (_, i) => i * 2).join(), '0,2,4', 'array-like from');
      check(Object.create({ 7: 'p' })[7], 'p', 'prototype property');
      check(Object.create(['a', 'b'])[1], 'b', 'array prototype');
      check(Object.create(new String('xy'))[1], 'y', 'string wrapper prototype');
      check(Object.create(new Uint8Array([4, 5]))[1], 5, 'typed array prototype');
      const getter = {}; Object.defineProperty(getter, 9, { get() { return 'g'; } });
      check(Object.create(getter)[9], 'g', 'inherited getter');
      check((function () { return Object.create(arguments)[0]; })('arg'), 'arg', 'arguments prototype');
      const proxied = Object.create(new Proxy({}, { get: (_, key) => 'proxy ' + key }));
      check(proxied[3], 'proxy 3', 'proxy prototype');
      Object.prototype[11] = 'shared';
      check({}[11], 'shared', 'Object.prototype index');
      delete Object.prototype[11];
      check({}[11], undefined, 'deleted Object.prototype index');
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "absent-index.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "absent-index.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}

#[test]
fn cached_accessor_reads_follow_getter_redefinitions() {
    // A site's accessor entry keeps whether the holder's slot holds the getter
    // (`AccessorFieldCache::slot_accessor`); redefined, shadowed and own getters must still
    // be the ones called. Expected output is Node's (v22).
    let source = r#"
const out = [];
class E { constructor(k) { this._k = k; } get key() { return this._k; } }
const items = [new E(1), new E(2), new E(3)];
const read = (o) => o.key;
for (let r = 0; r < 4; r++) {
  let sum = 0; for (const it of items) sum += read(it); out.push(sum);
  if (r === 0) Object.defineProperty(E.prototype, "key", { get() { return this._k * 10; }, configurable: true });
  if (r === 1) Object.defineProperty(items[1], "key", { get() { return 100; }, configurable: true });
  if (r === 2) Object.defineProperty(E.prototype, "key", { value: 7, configurable: true, writable: true });
}
// own accessors: each receiver of a shape keeps its own getter in the slot
const mk = (v) => { const o = {}; Object.defineProperty(o, "g", { get() { return v; }, configurable: true, enumerable: true }); return o; };
const own = [mk("a"), mk("b"), mk("c")]; const rg = (o) => o.g;
for (let r = 0; r < 3; r++) { out.push(own.map(rg).join("")); if (r === 0) Object.defineProperty(own[0], "g", { get() { return "z"; }, configurable: true }); if (r === 1) Object.defineProperty(own[2], "g", { set(v) {}, configurable: true }); }
// inherited through two levels, holder getter swapped by assignment to a setter-less accessor slot replacement
class A { get v() { return "A"; } } class B extends A {} class C extends B {}
const cs = [new C(), new C()]; const rv = (o) => o.v;
for (let r = 0; r < 3; r++) { out.push(cs.map(rv).join("")); if (r === 0) Object.defineProperty(A.prototype, "v", { get() { return "A2"; }, configurable: true }); if (r === 1) Object.defineProperty(B.prototype, "v", { get() { return "B"; }, configurable: true }); }
print(JSON.stringify(out));
"#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "accessor-reads.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [r#"[6,60,140,114,"abc","zbc","zbc","AA","A2A2","BB"]"#]
    );
}

#[test]
fn field_stores_to_cell_receivers_follow_their_descriptors() {
    // A store site whose receiver lives outside the object records (a RegExp's or a
    // function's cell) moves to the general cached write (`lane_set_field_miss`); stores
    // there must still honour read-only and frozen receivers. Expected output is Node's (v22).
    let source = r#"
const out = [];
const re = /a/y, fn = function () {}, arr = [1, 2];
const targets = [re, fn, arr, {}, new Map(), Object.create(null)];
function put(o, v) { o.lastIndex = v; o.tag = v; }
for (let r = 0; r < 40; r++) for (const t of targets) put(t, r);
for (const t of targets) out.push(t.lastIndex, t.tag);
Object.defineProperty(re, "lastIndex", { writable: false });
try { (function () { "use strict"; re.lastIndex = 5; })(); } catch (e) { out.push(e.constructor.name); }
re.lastIndex = 6; out.push(re.lastIndex);
Object.freeze(fn); put(fn, 99); out.push(fn.lastIndex, fn.tag);
const re2 = /b/g; for (let i = 0; i < 30; i++) { re2.lastIndex = i; out.push(re2.lastIndex === i); }
print(JSON.stringify(out));
"#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "cell-stores.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"[39,39,39,39,39,39,39,39,39,39,39,39,"TypeError",39,39,39,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true]"#
        ]
    );
}

#[test]
fn lane_inherited_constants_follow_prototype_writes() {
    // A lane body takes an inherited method or value as the constant its prototype held when
    // it compiled, only while that prototype is unchanged: a value write (callable or not), a
    // swapped prototype and a change up the chain each read what the interpreter reads.
    let source = r#"
      function Task(id) { this.id = id; this.link = null; }
      Task.prototype.run = function (x) { return x + this.id; };
      Task.prototype.weight = 3;
      function Other(id) { this.id = id; this.link = null; }
      Other.prototype.run = function (x) { return x * 2 + this.id; };
      Other.prototype.weight = 5;
      function loop(tasks, rounds) {
        let t = 0;
        for (let r = 0; r < rounds; r++) {
          for (let i = 0; i < tasks.length; i++) { const k = tasks[i]; t = (t + k.run(r) + k.weight) % 1000003; }
        }
        return t;
      }
      const tasks = []; for (let i = 0; i < 20; i++) tasks.push(i % 5 === 0 ? new Other(i) : new Task(i));
      let total = loop(tasks, 3000);
      Task.prototype.weight = 11;                       // value write, non-callable
      total += loop(tasks, 500);
      Task.prototype.run = function (x) { return x - this.id; };   // method replaced
      total += loop(tasks, 500);
      Object.setPrototypeOf(tasks[3], Other.prototype); // prototype swapped
      total += loop(tasks, 500);
      Object.prototype.weightless = 1; Task.prototype.weight = 7;  // chain change and value write
      total += loop(tasks, 500);
      globalThis.answer = total;
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(1225140.0));
}

#[test]
fn lane_inherited_reads_fold_deep_sibling_chains() {
    // Receivers of sibling classes share one field shape and differ in prototype, whose
    // methods sit one to three links up; their reads fold to each prototype's value
    // (`Vm::native_field_read_descriptors`), and a replaced override reads as the interpreter's.
    let source = r#"
     (function () {
      function inherits(child, parent) { function I() {} I.prototype = parent.prototype; child.prototype = new I(); }
      function C(s) { this.s = s; }
      C.prototype.mark = function () { return this.s + 1; };
      C.prototype.run = function () { return this.mark() * 2 + this.kind(); };
      function U(s) { this.s = s; } inherits(U, C);
      U.prototype.kind = function () { return 1; };
      function E(s) { this.s = s; } inherits(E, U);
      function B(s) { this.s = s; } inherits(B, C);
      B.prototype.kind = function () { return 3; };
      function S(s) { this.s = s; } inherits(S, B);
      S.prototype.mark = function () { return this.s + 100; };
      const xs = [new U(1), new E(2), new B(3), new S(4)];
      let t = 0;
      for (let r = 0; r < 20000; r++) for (let i = 0; i < xs.length; i++) t += xs[i].run();
      S.prototype.mark = function () { return this.s + 1000; };
      for (let r = 0; r < 2000; r++) for (let i = 0; i < xs.length; i++) t += xs[i].run();
      globalThis.answer = t;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(8748000.0));
}
