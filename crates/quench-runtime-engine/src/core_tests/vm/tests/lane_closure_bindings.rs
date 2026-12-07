//! VM regressions: lane closure bindings.

use super::*;

/// The `source` text of `capture_update_calls_keep_closure_semantics`.
const CAPTURE_UPDATE_CALLS_KEEP_CLOSURE_SEMANTICS_SOURCE: &str = r#"
      var out = [];
      function counter(start) { var c = start; return function () { c = (c + 1) | 0; return c; }; }
      function down(start) { var c = start; return function () { c = (c - 3) | 0; return c; }; }
      function drive(f, n) { var acc = 0; for (var i = 0; i < n; i++) acc = (acc + f()) | 0; return acc; }
      function tail(f) { return f(); }
      var bump = counter(0);
      out.push(drive(bump, 500), bump(), tail(bump));
      // The int32 wrap at both bounds, and a difference.
      var high = counter(2147483640);
      out.push(drive(high, 400), high());
      var low = down(-2147483640);
      out.push(drive(low, 400), low());
      // Extra values passed, and a receiver.
      out.push(bump(1, 2, 3), bump.call({}), drive(function () { return bump(7); }, 300));
      // Shared captures: two closures of one scope see each other's stores.
      function pair() { var c = 0; return [function () { c = (c + 1) | 0; return c; }, function () { c = (c + 10) | 0; return c; }, function () { return c; }]; }
      var p = pair();
      out.push(drive(p[0], 300), drive(p[1], 300), p[2]());
      // Recreated closures each start from their own scope.
      var made = 0;
      for (var k = 0; k < 300; k++) made = (made + drive(counter(k), 3)) | 0;
      out.push(made);
      // A capture holding other values: a string, a double, undefined, an object.
      function loose(v) { var c = v; return [function () { c = (c + 1) | 0; return c; }, function (x) { c = x; }]; }
      var l = loose(0);
      drive(l[0], 300);
      l[1]("12"); out.push(l[0]());
      l[1](2.75); out.push(l[0]());
      l[1](undefined); out.push(l[0]());
      l[1]({ valueOf: function () { return 41; } }); out.push(l[0]());
      l[1](4294967296 + 5); out.push(l[0]());
      // TDZ: a call before the binding's initialization throws, after it counts.
      function early() {
        var f = function () { c = (c + 1) | 0; return c; };
        var r = [];
        try { f(); } catch (e) { r.push(e.name); }
        let c = 0;
        for (var j = 0; j < 300; j++) f();
        r.push(f());
        return r.join(" ");
      }
      out.push(early(), early());
      // A const capture's update throws.
      function fixed() { const c = 1; var f = function () { c = (c + 1) | 0; return c; }; try { for (var j = 0; j < 300; j++) f(); } catch (e) { return e.name + " " + c; } }
      out.push(fixed());
      // An arrow counter and a counter whose result is unused.
      var n = 0;
      var arrow = () => (n = (n + 1) | 0);
      for (var a = 0; a < 300; a++) arrow();
      var quiet = counter(0);
      for (a = 0; a < 300; a++) quiet();
      out.push(n, quiet());
      print(out.join("|"));
    "#;

#[test]
fn capture_update_calls_keep_closure_semantics() {
    // A capture's int32 update by a constant runs its generated rows, and a plain call of a capture
    // leaf whose body is that update and its return runs the call: the int32 wrap both ways, extra
    // values and a receiver, a returned call, shared captures, recreated closures, captures holding
    // other values, a call in the binding's TDZ, a const binding and an arrow keep closure semantics.
    // Expected value is Node's (v22).
    let source = CAPTURE_UPDATE_CALLS_KEEP_CLOSURE_SEMANTICS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program =
        Engine::specialize(source, "capture_update_calls_keep_closure_semantics.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "125250|501|502|77000|-2147483255|-237400|2147482453|503|504|196350|45150|541500|3300|136350|121|3|0|42|6|ReferenceError 301|ReferenceError 301|TypeError 1|300|301"
        ]
    );
}

#[test]
fn lane_closures_share_and_update_their_promoted_environment() {
    // Closures a lane makes promote their frame's environment once: siblings share it,
    // later writes are seen, and per-iteration bindings stay distinct.
    let source = r#"
      const out = [];
      function counter() { let n = 0; const inc = () => ++n; const get = () => n; return [inc, get]; }
      function outer(a) { let b = a * 2; function mid(c) { const f = () => a + b + c; b++; return f; } return mid; }
      for (let i = 0; i < 3; i++) {
        const [inc, get] = counter(); inc(); inc(); out.push(get());
        const m = outer(i); const f1 = m(1); const f2 = m(10); out.push(f1(), f2(), f1.name, typeof f2);
        const fs = []; for (let j = 0; j < 3; j++) fs.push(() => j); out.push(fs.map(f => f()).join(''));
        const o = {}; out.push(Object.keys(o).length, Object.getPrototypeOf(o) === Object.prototype);
      }
      print(out.join(','));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-closures.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["2,3,12,f,function,012,0,true,2,6,15,f,function,012,0,true,2,9,18,f,function,012,0,true"]
    );
}

#[test]
fn lane_arrows_take_this_from_their_environment() {
    // Arrows called as frameless activations read `this` from the environment they
    // closed over: call/apply/bind receivers are ignored, a derived constructor's
    // arrow throws before `super()` and sees the object after, and strict and
    // sloppy outer functions keep their own `this`.
    let source = r#"
      const out = [];
      const obj = { tag: 'o', m() { const a = () => this.tag; const b = (x) => x + (this ? this.tag : '-'); return [a(), b(1), a.call({ tag: 'X' }), b.apply({ tag: 'Y' }, [2])].join(); } };
      class P { constructor() { this.v = 'p'; } }
      class D extends P { constructor() { const early = () => { try { return this.v; } catch (e) { return e.constructor.name; } }; out.push(early()); super(); const late = () => this.v; out.push(late(), early()); } }
      function sloppyOuter() { const a = () => typeof this; return a(); }
      function strictOuter() { 'use strict'; const a = () => this; return a(); }
      function args() { const a = () => arguments.length; return a(); }
      const top = () => typeof this;
      for (let i = 0; i < 3; i++) {
        out.push(obj.m());
        new D();
        out.push(sloppyOuter(), String(strictOuter()), strictOuter.call(5), args(1, 2, 3), top());
        const bound = (() => this).bind({ z: 1 }); out.push(typeof bound());
        out.push([1, 2, 3].map((x) => x * 2).join(''));
      }
      print(out.join('|'));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-arrows.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "o,1o,o,2o|ReferenceError|p|p|object|undefined|5|3|object|object|246|o,1o,o,2o|ReferenceError|p|p|object|undefined|5|3|object|object|246|o,1o,o,2o|ReferenceError|p|p|object|undefined|5|3|object|object|246"
        ]
    );
}

#[test]
fn lane_closures_of_one_function_keep_their_own_lexical_this() {
    // Arrows made by one function share its derived lane target; each keeps the `this` of
    // the call that made it, and a closure-making method's arrows see that method's receiver.
    let source = r#"
      function make() { return () => this.tag; }
      const a = { tag: 'a' }, b = { tag: 'b' };
      const out = [];
      for (let i = 0; i < 4; i++) {
        const fa = make.call(a), fb = make.call(b);
        out.push(fa() + fb());
        const o = { tag: 'o' + i, m() { const x = () => this.tag; return x(); } };
        out.push(o.m());
      }
      print(out.join(','));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-closure-this.js").unwrap())
        .unwrap();
    assert_eq!(output.borrow().as_slice(), ["ab,o0,ab,o1,ab,o2,ab,o3"]);
}

#[test]
fn lane_capture_stores_write_like_the_interpreter() {
    // A lane body stores to captures of enclosing scopes, and a callee it calls directly
    // resolves its own captures in its closure's scope, not its caller's.
    let source = r#"
      function scopeB() {
        let b = 100;
        let hits = 0;
        function g(x) { b = b + x; hits = hits + 1; if (x > 3) return g(x - 3) + b; return b + hits; }
        return { g, read: () => b * 1000 + hits };
      }
      function scopeA(g) {
        let a = 1;
        let log = null;
        function f(x) { log = { x, next: log }; a = a + (x & 1); return g(x) + a; }
        return { f, size: () => { let n = 0; for (let l = log; l !== null; l = l.next) n++; return n + a; } };
      }
      const B = scopeB(), A = scopeA(B.g);
      let total = 0;
      for (let i = 0; i < 4000; i++) { total = (total + A.f(i % 13)) % 1000000007; }
      globalThis.answer = (total * 7 + B.read() * 3 + A.size());
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(1843176980.0));
}

#[test]
fn lane_frame_stores_to_enclosing_bindings_write_like_the_interpreter() {
    // A frame run's own-scope capture stores (a module wrapper's `let` and `var`, written from a
    // function with no environment of its own; a captured `let` written from an arrow) write the
    // dense slot directly once admitted, keeping the barrier for object values, the dead zone of
    // a binding not yet initialized, and a mapped `arguments` object's aliasing.
    let source = r#"
      (function (exports) {
        let top = 0, objs = null;
        var vtop = 0;
        function f(n) {
          let cap = 0;
          const inner = () => { for (let i = 0; i < n; i++) { cap = i; objs = { i, next: objs }; } return cap; };
          for (let i = 0; i < n; i++) { top = i; vtop = vtop + 1; }
          return inner() + top;
        }
        function aliased(a) { const s = (v) => { a = v; }; for (let i = 0; i < 3000; i++) s(i); return a + arguments[0]; }
        function dead() { let r = 0; for (let i = 0; i < 300; i++) { try { late = i; } catch (e) { r++; } } return r; }
        let total = dead();
        let late;
        late = 0;
        for (let k = 0; k < 20; k++) total += f(500 + k);
        let len = 0; for (let o = objs; o; o = o.next) len++;
        globalThis.answer = total * 3 + vtop + len + aliased(1) + dead() + late;
      })({});
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(88597.0));
}

#[test]
fn lane_outer_captures_read_like_the_interpreter() {
    // A lane body reads a capture of an outer scope by the lane's own lookup, so a
    // reassigned `var`, a `let` and a widened value read as the interpreter's.
    let source = r#"
      function outer() {
        var scale = 3; let offset = 1; var total = 0;
        function middle(k) {
          function inner(x) { return (x * scale + offset) | 0; }
          var s = 0; for (var i = 0; i < 5; i++) s = (s + inner(i + k)) | 0; return s;
        }
        for (var k = 0; k < 3000; k++) { total = (total + middle(k)) | 0; if (k % 500 == 0) { scale++; offset = offset * 2; } }
        scale = 0.5;
        for (var k = 0; k < 200; k++) total = (total + middle(k)) | 0;
        return total;
      }
      globalThis.answer = outer();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(168662875.0));
}

/// The `source` text of `lane_capture_leaf_calls_keep_binding_semantics`.
const LANE_CAPTURE_LEAF_CALLS_SOURCE: &str = r#"
      function frames(e) {
        return e.stack.split("\n").slice(1, 3).map(function (l) { return l.trim().split(" ")[1].split(".").pop(); }).join(",");
      }
      function shared() {
        var c = 0;
        var inc = function () { c = (c + 1) | 0; return c; };
        var get = function () { return c; };
        var add = function (k) { c = (c + k) | 0; return c; };
        var s = 0;
        for (var i = 0; i < 3000; i++) s = (s + inc() + get() + add(i & 3)) | 0;
        return s + ":" + c;
      }
      print(shared());
      function perIteration() {
        var fs = [];
        for (let k = 0; k < 4; k++) fs.push(function () { k = (k + 3) | 0; return k; });
        var s = 0;
        for (var i = 0; i < 3000; i++) s = (s + fs[i & 3]()) | 0;
        return s + ":" + fs.map(function (f) { return f(); }).join("/");
      }
      print(perIteration());
      function tdz(early, store) {
        var f = store ? function () { y = 5; return y; } : function () { y = (y + 1) | 0; return y; };
        if (early) { try { f(); return "none"; } catch (e) { return e.constructor.name + ":" + e.message; } }
        let y = 0;
        return f;
      }
      function tdzRun() {
        var s = 0;
        for (var i = 0; i < 3000; i++) s = (s + tdz(false, (i & 1) === 1)()) | 0;
        return s + " " + tdz(true, false) + " " + tdz(true, true);
      }
      print(tdzRun());
      function constant() {
        const k = 1;
        var bad = function () { k = (k + 1) | 0; return k; };
        var ok = function () { return (k + 1) | 0; };
        var s = 0;
        for (var i = 0; i < 3000; i++) s = (s + ok()) | 0;
        try { bad(); } catch (e) { return s + " " + e.constructor.name + ":" + e.message; }
      }
      print(constant());
      function context() {
        var c = 0;
        var sloppyThis = function () { c = (c + 1) | 0; return this === globalThis ? 1 : 2; };
        var args = function () { c = (c + 1) | 0; return arguments.length; };
        var evals = function () { c = (c + 1) | 0; return eval("c"); };
        var o = { m: sloppyThis, n: function () { c = (c + 1) | 0; return c; } };
        var s = 0;
        for (var i = 0; i < 3000; i++) s = (s + sloppyThis() + o.m() + args(i, i) + o.n() + o.n.call(i)) | 0;
        s = (s + evals()) | 0;
        return s + ":" + c;
      }
      print(context());
      function recreated() {
        var make = function (start) { var c = start; return function () { c = (c + 1) | 0; return c; }; };
        var f = make(0), s = 0;
        for (var i = 0; i < 6000; i++) {
          if (i % 1000 === 999) f = make(i);
          s = (s + f()) | 0;
        }
        return s;
      }
      print(recreated());
      function throwsIn() {
        var c = 0;
        var deep = function () { c = (c + 1) | 0; return c.x.y; };
        var plain = function () { c = (c + 1) | 0; return c; };
        var s = 0;
        for (var i = 0; i < 3000; i++) s = (s + plain()) | 0;
        var out = [s];
        try { deep(); } catch (e) { out.push(e.constructor.name + " " + frames(e)); }
        var prepare = Error.prepareStackTrace;
        Error.prepareStackTrace = function (e, sites) { return sites[0].getFunctionName() + "/" + sites[0].getTypeName() + "/" + typeof sites[0].getThis(); };
        try { deep(); } catch (e) { out.push(e.stack); }
        try { deep.call(5); } catch (e) { out.push(e.stack); }
        try { ({ deep: deep }).deep(); } catch (e) { out.push(e.stack); }
        Error.prepareStackTrace = prepare;
        return out.join(" | ");
      }
      print(throwsIn());
      function wide() {
        var decl = [];
        for (var j = 0; j < 70; j++) decl.push("a" + j + " = " + j);
        return new Function("var fs = []; for (let " + decl.join(", ") + ", k = 0; k < 4; k++) fs.push(function () { a69 = (a69 + k) | 0; return a69; });" +
          "var s = 0; for (var i = 0; i < 3000; i++) s = (s + fs[i & 3]()) | 0; return s + ':' + fs.map(function (f) { return f(); }).join('/');")();
      }
      print(wide());
    "#;

#[test]
fn lane_capture_leaf_calls_keep_binding_semantics() {
    // Leaves reading and storing captures (`CallEntry::CaptureLeaf`, a store followed by a
    // read of its capture as one record): shared captures, per-iteration and wide per-iteration
    // bindings, TDZ and constant stores, sloppy `this`, `arguments` and direct eval beside
    // them, closures recreated after warm-up, and a throw's frames and receiver (expected
    // values from Node).
    assert_eq!(
        leaf_call_output(LANE_CAPTURE_LEAF_CALLS_SOURCE, "capture-leaves.js").0,
        [
            "33741000:7500",
            "3384000:2253/2254/2255/2256",
            "9000 ReferenceError:Cannot access 'y' before initialization ReferenceError:Cannot access 'y' before initialization",
            "6000 TypeError:Assignment to constant variable.",
            "45042001:15001",
            "18003000",
            "4501500 | TypeError deep,throwsIn | deep/null/object | deep/Number/object | deep/Object/object",
            "1896750:69/820/1571/2322",
        ]
    );
}

#[test]
fn lane_leaf_calls_share_captures_and_store_their_own_receiver() {
    // Closures sharing a capture see each other's stores through leaf calls, and a leaf whose
    // read stores to `this` (`row_get_field_sink`) makes its receiver its own, not its
    // caller's (expected values from Node).
    let source = r#"
      function make() {
        var c = 0;
        return {
          bump: function () { c = (c + 1) | 0; return c; },
          reset: function (v) { c = v; },
          read: function () { return c; },
        };
      }
      function Holder() { this.a = "holder"; }
      // A sink store (`this.a = o.b.c`) writes the callee's receiver, not its caller's.
      function sink(o) { this.a = o.b.c; }
      Holder.prototype.run = function (n) {
        var k = make(), other = make(), y = { a: 0, sink: sink }, s = 0;
        for (var i = 0; i < n; i++) {
          s = (s + k.bump() + other.bump()) | 0;
          if (i === 1000) k.reset(500);
          y.sink({ b: { c: i } });
        }
        return [s, k.read(), other.read(), y.a, this.a].join(",");
      };
      print(new Holder().run(3000));
    "#;
    assert_eq!(
        leaf_call_output(source, "leaf-captures.js").0,
        ["8001501,2499,3000,2999,holder"]
    );
}
