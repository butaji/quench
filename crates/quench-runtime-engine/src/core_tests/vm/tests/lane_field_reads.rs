//! VM regressions: lane field reads.

use super::*;

#[test]
fn lane_polymorphic_field_hints_keep_lookup_semantics() {
    // A polymorphic read keeps its last own entry as its record's hint: receivers of one
    // shape, then alternating ones, a site a prototype's entry answers, which drops the hint,
    // and receivers whose field changes value, shape or holder all read what the general
    // lookup reads, from a plain record and a returning one.
    let source = r#"
      const out = [];
      function get(o) { return o.x; }
      function read(o) { const v = o.x; return v + 1; }
      const os = [{ x: 1, a: 0 }, { x: 2, b: 0 }, { x: 3, c: 0 }];
      let s = 0;
      for (let r = 0; r < 200; r++) for (let k = 0; k < 3; k++) { const o = os[r < 100 ? 0 : k]; s += get(o) + read(o); }
      out.push(s);
      class B {} B.prototype.x = 40;
      const held = [new B(), { x: 5, d: 0 }, new B()];
      s = 0; for (let r = 0; r < 100; r++) for (const o of held) s += read(o) + get(o);
      out.push(s);
      os[0].x = "s"; delete os[1].b; os[1].x = 7; B.prototype.x = 1;
      out.push(os.map(get).join(","), os.map(read).join(","), held.map(read).join(","));
      print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "lane-polymorphic-hints.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["2400 17300 s,7,3 s1,8,4 2,6,2"]
    );
}

#[test]
fn lane_field_reads_of_strings_and_hashed_sites_keep_lookup_semantics() {
    // A string's `length` read in the lane answers its own length, whatever its chain holds,
    // while other receivers at the same site read theirs; a site past its inline shapes
    // answers own and prototype fields from its hashed entries and sees a prototype change.
    let source = r#"
      const out = [];
      class T { constructor(s) { this.input = s; } len() { return this.input.length; } }
      let n = 0; const t = new T("abcdef");
      for (let i = 0; i < 1000; i++) n += t.len();
      out.push(n);
      t.input = [1, 2]; out.push(t.len());
      t.input = { length: "own" }; out.push(t.len());
      String.prototype.length = 99; out.push(new T("xy").len());
      const shapes = [];
      for (let k = 0; k < 12; k++) { const o = { ["f" + k]: k, type: "t" + k }; shapes.push(o); }
      function Proto() {} Proto.prototype.type = "proto";
      for (let k = 0; k < 3; k++) { const o = new Proto(); o["g" + k] = k; shapes.push(o); }
      function readType(o) { return o.type; }
      for (let r = 0; r < 50; r++) for (const o of shapes) readType(o);
      out.push(shapes.map(readType).join(","));
      Proto.prototype.type = "changed"; out.push(readType(shapes[13]));
      print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "lane-field-reads.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["6000 2 own 2 t0,t1,t2,t3,t4,t5,t6,t7,t8,t9,t10,t11,proto,proto,proto changed"]
    );
}

#[test]
fn nested_reads_follow_their_first_steps_hint_across_shapes() {
    // A nested read's record keeps the own entry its first step last hit as its hint
    // (`lane_nested_value`): bases of two layouts holding the first field at different
    // slots, alternating and in runs, a prototype-held first field, and a parser whose `this`
    // gains a field mid-run each read the field the layout in hand holds. Expected value is
    // Node's (v26).
    let source = r#"
      function A(t) { this.t = t; }
      function B(t) { this.pad = 0; this.t = t; }
      function C() {}
      C.prototype.t = { label: 5 };
      var leafA = { label: 7 }, leafB = { label: 9 };
      function read(o) { return o.t.label; }
      function Parser(late) { this.type = leafA; this.pos = 0; if (late) this.inTemplate = true; }
      Parser.prototype.label = function () { return this.type.label; };
      var s = 0, i;
      for (i = 0; i < 300; i++) s += read(new A(leafA));
      for (i = 0; i < 300; i++) s += read(new B(leafB));
      for (i = 0; i < 300; i++) s += read(i & 1 ? new A(leafA) : new B(leafB));
      for (i = 0; i < 300; i++) s += read(i % 3 ? new C() : new A(leafB));
      var early = new Parser(false), late = new Parser(true);
      for (i = 0; i < 600; i++) s += (i < 200 || i > 400 ? early : late).label();
      late.type = leafB;
      for (i = 0; i < 300; i++) s += late.label() + early.label();
      print(String(s));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "nested-read-hints.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["18100"]);
}

/// The `prototype` text of `monomorphic_field_sites_follow_prototypes_integrity_and_globals`.
const MONOMORPHIC_FIELD_SITES_FOLLOW_PROTOTYPES_INTEGRITY_AND_GLOBALS_PROTOTYPE: &str = r#"
      var out = [];
      function P() {}
      P.prototype.k = 5;
      function readK(o) { return o.k; }
      var o = new P(), s = 0, i;
      for (i = 0; i < 300; i++) s += readK(o);
      out.push(s);
      P.prototype.k = 7;
      out.push(readK(o));
      for (i = 0, s = 0; i < 300; i++) s += readK(o);
      out.push(s);
      var shadow = new P();
      shadow.k = 11;
      out.push(readK(shadow), readK(o));
      Object.setPrototypeOf(o, { k: 13 });
      out.push(readK(o));
      Object.setPrototypeOf(o, P.prototype);
      out.push(readK(o));
      var calls = 0;
      Object.defineProperty(P.prototype, "k", { get: function () { calls++; return this === o ? 17 : 19; }, configurable: true });
      out.push(readK(o), readK(new P()), calls);
      delete P.prototype.k;
      out.push(String(readK(o)));
      Object.prototype.k = "object k";
      out.push(readK(o));
      delete Object.prototype.k;
      P.prototype.k = 23;
      for (i = 0, s = 0; i < 300; i++) s += readK(o);
      out.push(s);
      Object.freeze(P.prototype);
      out.push(readK(o));
      print(out.join("|"));
    "#;

/// The `stores` text of `monomorphic_field_sites_follow_prototypes_integrity_and_globals`.
const MONOMORPHIC_FIELD_SITES_FOLLOW_PROTOTYPES_INTEGRITY_AND_GLOBALS_STORES: &str = r#"
      var out = [];
      function put(o, x) { o.v = x; return o.w; }
      function C() { this.v = 0; }
      C.prototype.set = function (x) { this.v = x; };
      function strictPut(o, x) { "use strict"; o.v = x; }
      var o = { v: 3, w: 4 }, c = new C(), s = 0, i;
      for (i = 0; i < 300; i++) { s += put(o, i); c.set(i); s += c.v; }
      out.push(s, o.v, c.v);
      put(o, 1 << 30); c.set(-(1 << 30) - 1);
      out.push(o.v, o.w, c.v);
      put(o, 2.5); c.set("str");
      out.push(o.v, o.w, c.v);
      put(o, o); c.set(null);
      out.push(o.v === o, o.w, c.v);
      for (i = 0; i < 300; i++) { put(o, i); c.set(i); }
      out.push(o.v, c.v);
      Object.defineProperty(o, "v", { writable: false });
      put(o, 99);
      out.push(o.v);
      try { strictPut(o, 98); out.push("no throw"); } catch (e) { out.push(e.constructor.name); }
      Object.freeze(c);
      c.set(1234);
      out.push(c.v);
      var d = new C();
      for (i = 0; i < 300; i++) d.set(i);
      var seen = [];
      Object.defineProperty(d, "v", { set: function (x) { seen.push(x); }, get: function () { return "got"; }, configurable: true });
      d.set(41);
      out.push(d.v, seen.join(","));
      var e = new C();
      Object.defineProperty(C.prototype, "v", { set: function (x) { seen.push("proto " + x); }, configurable: true });
      e.set(42);
      out.push(e.v, seen.join(","));
      var f = new C();
      out.push(f.v);
      f.set(43);
      out.push(f.v, seen.join(","));
      print(out.join("|"));
    "#;

/// The `globals` text of `monomorphic_field_sites_follow_prototypes_integrity_and_globals`.
const MONOMORPHIC_FIELD_SITES_FOLLOW_PROTOTYPES_INTEGRITY_AND_GLOBALS_GLOBALS: &str = r#"
      var out = [];
      var g = 5;
      globalThis.h = 6;
      function readG() { return g; }
      function readH() { return typeof h === "undefined" ? "absent" : h; }
      function readHPlain() { try { return h; } catch (e) { return e.constructor.name; } }
      var s = 0, i;
      for (i = 0; i < 300; i++) s += readG() + readH() + readHPlain();
      out.push(s);
      g = 8; h = 9;
      out.push(readG(), readH(), readHPlain());
      out.push(delete globalThis.g, readG());
      out.push(delete globalThis.h, readH(), readHPlain());
      var calls = 0;
      Object.defineProperty(globalThis, "h", { get: function () { calls++; return 10; }, configurable: true });
      for (i = 0, s = 0; i < 300; i++) s += readH() + readHPlain();
      out.push(s, calls);
      Object.defineProperty(globalThis, "h", { value: 12, writable: false, configurable: true });
      h = 13;
      out.push(readH(), readHPlain());
      Object.defineProperty(globalThis, "g", { value: 14 });
      out.push(readG());
      g = 15;
      out.push(readG(), Object.getOwnPropertyDescriptor(globalThis, "g").writable);
      print(out.join("|"));
    "#;

#[test]
fn monomorphic_field_sites_follow_prototypes_integrity_and_globals() {
    // A monomorphic prototype read answers from its record's hint (`Vm::holder_hint_hit`), an
    // own store from its record's entry into packed inline or arena storage
    // (`Object::exact_storage`), and a constant operand's integer is proved once
    // (`lane_operator_integer_constant`). Warmed sites then see a prototype value replaced,
    // `setPrototypeOf`, a shadowing own property, an accessor added to the prototype, a deleted
    // and re-added holder, values past the narrow range, a non-writable or frozen target, an
    // accessor on the receiver or its prototype, and a global property redefined, deleted and
    // made a getter. Expected values are Node's (v22, as a script).
    let prototype = MONOMORPHIC_FIELD_SITES_FOLLOW_PROTOTYPES_INTEGRITY_AND_GLOBALS_PROTOTYPE;
    let stores = MONOMORPHIC_FIELD_SITES_FOLLOW_PROTOTYPES_INTEGRITY_AND_GLOBALS_STORES;
    let globals = MONOMORPHIC_FIELD_SITES_FOLLOW_PROTOTYPES_INTEGRITY_AND_GLOBALS_GLOBALS;
    for (source, expected) in [
        (
            prototype,
            "1500|7|2100|11|7|13|7|17|19|2|undefined|object k|6900|23",
        ),
        (
            stores,
            "46050|299|299|1073741824|4|-1073741825|2.5|4|str|true|4||299|299|299|TypeError|299|got|41|42|41|||41,proto 0,proto 43",
        ),
        (
            globals,
            "5100|8|9|9|false|8|true|absent|ReferenceError|6000|900|12|12|14|15|true",
        ),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = Engine::specialize(source, "monomorphic-field-sites.js").unwrap();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), [expected]);
    }
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_own_field_reads_fall_back_exactly() {
    assert_lane_matches_interpreter(
        LANE_OWN_FIELD_READS_FALL_BACK_EXACTLY_SOURCE,
        "js-jit-general-own-field.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_returned_own_field_reads_fall_back_exactly() {
    assert_lane_matches_interpreter(
        r#"
      function readX(object) { return object.x; }
      const wide = () => ({ a: 1, b: 2, c: 3, d: 4, x: 5 });
      const plain = wide();
      for (let index = 0; index < 64; index++) {
        if (readX(plain) !== 5) throw Error('hot own field');
      }
      plain.x = 50;
      if (readX(plain) !== 50) throw Error('live value');
      let getterCalls = 0;
      const accessor = wide();
      Object.defineProperty(accessor, 'x', { get() { getterCalls++; return 9; } });
      if (readX(accessor) !== 9 || getterCalls !== 1) throw Error('accessor');
      const proxy = new Proxy(wide(), { get(target, key) { return key === 'x' ? 7 : target[key]; } });
      if (readX(proxy) !== 7) throw Error('proxy');
      const dictionary = wide();
      for (let index = 0; index < 64; index++) dictionary['k' + index] = index;
      delete dictionary.a;
      if (readX(dictionary) !== 5) throw Error('dictionary');
      const deleted = wide();
      delete deleted.x;
      if (readX(deleted) !== undefined) throw Error('deleted');
      if (readX({ x: 3 }) !== 3) throw Error('inline storage');
      if (readX(Object.create(plain)) !== 50) throw Error('prototype holder');
      let threw = false;
      try { readX(null); } catch (error) { threw = error instanceof TypeError; }
      if (!threw) throw Error('nullish receiver');
    "#,
        "js-jit-general-own-field-return.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_initialized_this_reads_fall_back_exactly() {
    assert_lane_matches_interpreter(
        r#"
      function readThis() { const value = this.x; if (value === null) return null; return value; }
      const plain = { a: 1, b: 2, c: 3, x: 5 };
      plain.read = readThis;
      for (let index = 0; index < 64; index++) {
        if (plain.read() !== 5) throw Error('own field');
      }
      Object.defineProperty(plain, 'x', { get() { return 9; } });
      if (plain.read() !== 9) throw Error('accessor');
      if (readThis.call(Object.create({x: 7})) !== 7) throw Error('prototype');
      let threw = false;
      try { readThis.call(null); } catch (error) { threw = error instanceof TypeError; }
      if (threw) throw Error('sloppy this conversion');
    "#,
        "js-jit-this-field.js",
        &[],
    );
}

#[test]
fn lane_field_reads_speculate_on_slot_representations_like_the_interpreter() {
    // A slot that has held only int32 values is read as one; a lane store of a wider value
    // joins it, and a read the slot no longer matches leaves, so a field that widens to a
    // double and then a string mid-run reads as the interpreter does.
    let source = r#"(function () {
      function Point(x, y) { this.x = x; this.y = y; }
      function sum(p, n) { var s = 0; for (var i = 0; i < n; i++) s = (s + p.x + p.y) | 0; return s; }
      function bump(p, v) { p.y = v; return p.y; }
      var p = new Point(3, 4), total = 0, mixed = 0;
      for (var k = 0; k < 3000; k++) total = (total + sum(p, 50)) | 0;
      for (var k = 0; k < 3000; k++) total += bump(p, k & 7);
      bump(p, 0.5);
      for (var k = 0; k < 600; k++) total = (total + sum(p, 50)) | 0;
      bump(p, "1");
      for (var k = 0; k < 600; k++) mixed = (mixed + sum(p, 3) + (p.x + p.y).length) | 0;
      globalThis.answer = total * 7 + mixed;
    })();"#;
    let program = Engine::specialize(source, "lane-field-representations.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.program_state.programs.enable_js_lane_methods();
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        assert_eq!(vm.core.heap.unrepresented_slots(), 0);
        let global = vm.core.realm.globals;
        let atom = vm.intern_atom("answer");
        answers.push(vm.own_property(global, atom).and_then(Value::as_number));
    }
    // Node's answer for the same program.
    assert_eq!(answers, [Some(10119300.0); 2]);
}
