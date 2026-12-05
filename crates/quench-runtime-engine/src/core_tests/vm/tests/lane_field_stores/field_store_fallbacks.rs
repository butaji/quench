//! Lane field store tests: field store fallbacks.

use super::*;

#[test]
fn lane_polymorphic_field_stores_keep_assignment_semantics() {
    // A store site past one shape writes each recorded shape's slot in the lane; a receiver
    // that gains the property, a frozen one and an accessor still take the general store.
    let source = r#"
      const out = [];
      class P { constructor(k) { this["w" + k] = k; this.pos = 0; } step(v) { this.pos = v; } }
      const ps = []; for (let k = 0; k < 6; k++) ps.push(new P(k));
      for (let r = 0; r < 100; r++) for (const p of ps) p.step(r + p.pos);
      out.push(ps.map((p) => p.pos).join(","));
      function set(o, v) { o.x = v; }
      const os = [{ x: 0, a: 1 }, { x: 0, b: 1 }, { x: 0, c: 1 }];
      for (let r = 0; r < 50; r++) for (const o of os) set(o, r);
      const fresh = {}; set(fresh, "added"); out.push(fresh.x, os.map((o) => o.x).join(","));
      const frozen = Object.freeze({ x: 1, a: 1 }); set(frozen, 9); out.push(frozen.x);
      const acc = { a: 1, set x(v) { out.push("setter " + v); } }; set(acc, 5);
      print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "lane-polymorphic-stores.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["4950,4950,4950,4950,4950,4950 added 49,49,49 1 setter 5"]
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_own_field_stores_fall_back_exactly() {
    assert_lane_matches_interpreter(
        LANE_OWN_FIELD_STORES_FALL_BACK_EXACTLY_SOURCE,
        "js-jit-general-own-field-store.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_fused_field_copy_preserves_effects_and_collection() {
    assert_lane_matches_interpreter(
        r#"
      function copy() { this.out = this.holder.value; return this.out; }
      function install(owner, n) { owner.holder.value = { n }; owner.copy(); }
      const holder = { a: 1, b: 2, value: 7 };
      const target = { a: 1, b: 2, c: 3, holder, out: 0, copy };
      for (let i = 0; i < 64; i++) if (target.copy() !== 7) throw Error('field copy');
      $262.gc();
      install(target, 8);
      install(target, 9);
      $262.gc();
      if (target.out.n !== 9) throw Error('field copy barrier');
      let reads = 0;
      Object.defineProperty(holder, 'value', { get() { reads++; return 10; }, configurable: true });
      if (target.copy() !== 10 || reads !== 1) throw Error('getter fallback');
      Object.defineProperty(holder, 'value', { value: 11, writable: true, configurable: true });
      let writes = 0;
      Object.defineProperty(target, 'out', { set(value) { writes += value; }, configurable: true });
      target.copy();
      if (writes !== 11) throw Error('setter fallback');
    "#,
        "js-jit-field-copy.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_initialized_this_loads_preserve_lexical_fallback() {
    assert_lane_matches_interpreter(
        r#"
      function receiver() { 'use strict'; const value = this; if (value === null) return 1; return value; }
      const object = { receiver };
      for (let i = 0; i < 64; i++) if (object.receiver() !== object) throw Error('this identity');
      if (receiver.call(null) !== 1 || receiver.call(undefined) !== undefined) throw Error('strict this');
      class Base {}
      class Derived extends Base {
        constructor() {
          const read = () => this;
          let caught = false;
          try { read(); } catch (error) { caught = error instanceof ReferenceError; }
          if (!caught) throw Error('uninitialized lexical this');
          super();
          if (read() !== this) throw Error('initialized lexical this');
        }
      }
      new Derived();
    "#,
        "js-jit-load-this.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_initialized_this_writes_fall_back_exactly() {
    assert_lane_matches_interpreter(
        r#"
      function write(value) { this.x = value; }
      function writeStrict(value) { 'use strict'; this.x = value; }
      function setYoung(owner, n) { owner.write({ n }); }
      const target = { a: 1, b: 2, c: 3, x: 0, write, writeStrict };
      for (let i = 0; i < 64; i++) { target.write(i); target.writeStrict(i + 1); }
      if (target.x !== 64) throw Error('cached writes');
      $262.gc();
      setYoung(target, 7);
      setYoung(target, 8);
      $262.gc();
      if (target.x.n !== 8) throw Error('heap write barrier');
      let seen = 0;
      Object.defineProperty(target, 'x', { set(value) { seen = value; }, configurable: true });
      target.write(71);
      if (seen !== 71) throw Error('accessor');
      Object.defineProperty(target, 'x', { value: 1, writable: false, configurable: true });
      target.write(2);
      if (target.x !== 1) throw Error('sloppy readonly');
      let threw = false;
      try { target.writeStrict(2); } catch (error) { threw = error instanceof TypeError; }
      if (!threw || target.x !== 1) throw Error('strict readonly');
      let proxyCalls = 0;
      const proxy = new Proxy(target, { set() { proxyCalls++; return true; } });
      write.call(proxy, 5);
      if (proxyCalls !== 1) throw Error('proxy');
    "#,
        "js-jit-this-store.js",
        &[],
    );
}

#[test]
fn lane_feedback_stores_take_polymorphic_own_slots() {
    // A store to `this` across receivers of two shapes, which a body left at, stores through
    // the site's megamorphic own entries (`Vm::polymorphic_own_field_store_hit`), a widening
    // double among them, and every read sees what the interpreter's does.
    let source = r#"
     (function () {
      function inherits(child, parent) { function I() {} I.prototype = parent.prototype; child.prototype = new I(); }
      function B(a) { this.a = a; this.direction = 0; }
      B.prototype.choose = function (k) { this.direction = (k & 1) ? 1 : -1; if (k % 7 === 0) this.direction = 0.5; return this.direction; };
      function S(a) { this.a = a; this.direction = 0; this.scale = 2; this.offset = 3; } inherits(S, B);
      const xs = [new B(1), new S(2), new B(3), new S(4)];
      let t = 0;
      for (let r = 0; r < 30000; r++) for (let i = 0; i < xs.length; i++) t += xs[i].choose(r + i) + xs[i].direction;
      globalThis.answer = t;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(17138.0));
}
