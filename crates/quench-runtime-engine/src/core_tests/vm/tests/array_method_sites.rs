//! VM regressions: array method sites.

use super::*;

/// The `source` text of `lane_array_and_function_method_reads_follow_their_holder_hint`.
const LANE_ARRAY_AND_FUNCTION_METHOD_READS_FOLLOW_THEIR_HOLDER_HINT_SOURCE: &str = r#"
      var out = [];
      function put() { for (var k = 0; k < arguments.length; k++) out[out.length] = arguments[k]; }
      function readPush(a) { return a.push; }
      function readCall(f) { return f.call; }
      function id(x) { return x; }
      var i, hits = 0, plain = [], proto = { push: "proto push" };
      for (i = 0; i < 300; i++) hits += readPush(plain) === Array.prototype.push ? 1 : 0;
      var moved = [];
      Object.setPrototypeOf(moved, proto);
      put(hits, readPush(moved), readPush(plain) === Array.prototype.push);
      var savedPush = Array.prototype.push;
      Array.prototype.push = "replaced";
      put(readPush(plain));
      delete Array.prototype.push;
      put(String(readPush(plain)));
      Object.prototype.push = "object push";
      put(readPush(plain));
      delete Object.prototype.push;
      Array.prototype.push = savedPush;
      put(readPush(plain) === savedPush);
      var shadowed = [];
      shadowed.push = "own";
      put(readPush(shadowed), readPush(plain) === savedPush);
      for (i = 0; i < 300; i++) hits += readCall(id) === Function.prototype.call ? 1 : 0;
      var savedCall = Function.prototype.call;
      Function.prototype.call = "replaced call";
      put(hits, readCall(id));
      Function.prototype.call = savedCall;
      var ownCall = function () {};
      ownCall.call = "own call";
      put(readCall(ownCall), readCall(id) === savedCall);
      print(out.join("|"));
    "#;

#[test]
fn lane_array_and_function_method_reads_follow_their_holder_hint() {
    // An array's or function's method read its prototype answered keeps that read as its record's
    // hint (`Vm::holder_hint_hit`): an array moved to another prototype, the method replaced,
    // deleted (Object.prototype's then answers) and restored, an own method shadowing it, and
    // Function.prototype.call replaced and shadowed each read what the receiver in hand inherits.
    // Expected value is Node's.
    let source = LANE_ARRAY_AND_FUNCTION_METHOD_READS_FOLLOW_THEIR_HOLDER_HINT_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(
        source,
        "lane_array_and_function_method_reads_follow_their_holder_hint.js",
    )
    .unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "300|proto push|true|replaced|undefined|object push|true|own|true|600|replaced call|own call|true"
        ]
    );
}

/// The program source of `lane_array_push_pop_sites_keep_array_semantics`.
const LANE_ARRAY_PUSH_POP_SITES_KEEP_ARRAY_SEMANTICS_SOURCE: &str = r#"
      var out = [];
      function pp(a, v) { a.push(v); return a.pop(); }
      function push1(a, v) { return a.push(v); }
      function pop1(a) { return a.pop(); }
      function tryPush(a, v) { try { return a.push(v); } catch (e) { return e.constructor.name; } }
      function tryPop(a) { try { return a.pop(); } catch (e) { return e.constructor.name; } }
      var s = 0, i, a = [];
      for (i = 0; i < 300; i++) s += pp(a, i);
      out.push(s, a.length);
      // A hole at the end: pop reads the prototype chain.
      var holes = [1, , 3];
      holes.length = 2;
      for (i = 0; i < 50; i++) push1(holes, i);
      out.push(holes.length, String(pop1([5, , ])), 1 in holes);
      // Indexed property on Array.prototype after warm-up: a hole there reads it, a push past
      // a prototype setter calls it.
      var b = [];
      for (i = 0; i < 300; i++) push1(b, i);
      Object.defineProperty(Array.prototype, "400", { set: function (v) { out.push("setter " + v); }, get: function () { return "proto"; }, configurable: true });
      for (i = 0; i < 120; i++) push1(b, i);
      out.push(b.length, b[400], Object.prototype.hasOwnProperty.call(b, 400));
      delete Array.prototype[400];
      var c = [];
      c.length = 3;
      Object.prototype[2] = "objproto";
      out.push(String(pop1(c)), c.length);
      delete Object.prototype[2];
      Object.prototype[0] = "zero";
      var d = [];
      for (i = 0; i < 3; i++) push1(d, i);
      out.push(d.join(","));
      delete Object.prototype[0];
      // Frozen, sealed, non-extensible, non-writable length.
      var frozen = Object.freeze([1, 2]);
      var sealed = Object.seal([1, 2]);
      var closed = Object.preventExtensions([1, 2]);
      var fixed = [1, 2]; Object.defineProperty(fixed, "length", { writable: false });
      for (i = 0; i < 3; i++) {
        out.push(tryPush(frozen, 9), tryPop(frozen), tryPush(sealed, 9), tryPop(sealed), tryPush(closed, 9), tryPop(closed), tryPush(fixed, 9), tryPop(fixed));
      }
      out.push(frozen.length, sealed.length, closed.length, fixed.length);
      // Zero and many arguments.
      var e = [1];
      function pushMany(a) { return a.push(); }
      function pushLots(a) { return a.push(1, 2, 3, 4, 5, 6, 7); }
      for (i = 0; i < 100; i++) { pushMany(e); pushLots(e); }
      out.push(e.length, e[e.length - 1]);
      // Redefined push and pop.
      var saved = Array.prototype.push, savedPop = Array.prototype.pop;
      Array.prototype.push = function (v) { return "mine " + v; };
      Array.prototype.pop = function () { return "popped"; };
      var mine = [push1([], 4), pop1([1])];
      Array.prototype.push = saved; Array.prototype.pop = savedPop;
      out.push(mine[0], mine[1]);
      var own = [];
      own.push = function () { return "own"; };
      out.push(push1(own, 1), push1([], 1));
      // Array-likes and other receivers through the same sites.
      var like = { length: 2, push: Array.prototype.push, pop: Array.prototype.pop };
      out.push(push1(like, "x"), like.length, like[2], String(pop1(like)), like.length);
      String.prototype.push = Array.prototype.push;
      out.push(tryPush("str", 1));
      delete String.prototype.push;
      print(out.join("|"));
    "#;

#[test]
fn lane_array_push_pop_sites_keep_array_semantics() {
    // A call site of Array.prototype.push or pop appends or removes in place where the receiver's
    // elements are ordinary and dense and no prototype holds an index (`Vm::array_push_one`,
    // `Vm::array_pop_dense`): holes, indexed accessors and values added to Array.prototype and
    // Object.prototype after the sites warm, frozen, sealed and non-extensible arrays, a
    // non-writable length, zero and many values, redefined and shadowed methods, and array-like
    // and primitive receivers each keep the generic steps. Expected value is Node's.
    let source = LANE_ARRAY_PUSH_POP_SITES_KEEP_ARRAY_SEMANTICS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program =
        Engine::specialize(source, "lane_array_push_pop_sites_keep_array_semantics.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "44850|0|52|undefined|false|setter 100|420|proto|false|objproto|2|0,1,2|TypeError|TypeError|TypeError|TypeError|TypeError|2|TypeError|TypeError|TypeError|TypeError|TypeError|TypeError|TypeError|1|TypeError|TypeError|TypeError|TypeError|TypeError|TypeError|TypeError||TypeError|TypeError|2|2|0|2|701|7|mine 4|popped|own|1|3|3|x|x|2|TypeError"
        ]
    );
}
