//! VM regressions: lane construction plans.

use super::*;

#[test]
fn lane_constructions_forward_plain_loaded_arguments() {
    // A loop the lane runs constructs through a forwarding constructor
    // (`this.initialize.apply(this, arguments)`): its frameless activation reads the
    // unmaterialized `arguments`, never a local of the frame the lane runs in.
    let source = r#"
      var Class = { create: function () { return function () { this.initialize.apply(this, arguments); }; } };
      var P = Class.create();
      P.prototype = { initialize: function (a, b) { this.a = a; this.b = b; } };
      var Q = Class.create();
      Q.prototype = { initialize: function () { this.n = arguments.length; this.first = arguments[0]; } };
      function run() {
        var s = 0;
        for (var i = 0; i < 2000; i++) { var p = new P(i, 2); s += p.a + p.b; }
        return s;
      }
      function run2() {
        var s = 0;
        for (var i = 0; i < 2000; i++) { var q = new Q(i, 1, 2); s += q.n + q.first; }
        return s;
      }
      print(run() + " " + run2());
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "lane-forwarding-construct.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["2003000 2005000"]);
}

#[test]
fn returned_forwarded_constructions_finish_in_the_lane() {
    // `return new V(…)` of forwarding constructors whose initializers are stores, from
    // activations and from the frame's own return, before and after the initializer is
    // replaced. Expected values are Node's (v26).
    let source = r#"
      "use strict";
      var Class = { create: function() { return function() { this.initialize.apply(this, arguments); }; } };
      var V = Class.create();
      V.prototype = { initialize: function(x, y, z) { this.x = (x ? x : 0); this.y = (y ? y : 0); this.z = (z ? z : 0); },
        add: function(o) { return new V(this.x + o.x, this.y + o.y, this.z + o.z); } };
      var C = Class.create();
      C.prototype = { initialize: function(r) { if (!r) r = 0.5; this.r = r; } };
      function mk(k) { return new C(k % 3); }
      function deep(k) { return k ? deep(k - 1) : new V(k, 1); }
      var a = new V(1, 2, 3), s = 0, out = [];
      for (var i = 0; i < 5000; i++) { a = a.add(new V(i % 2, 0, -1)); s += mk(i).r; }
      out.push(JSON.stringify(a), s, JSON.stringify(deep(20)), JSON.stringify(mk(0)), Object.keys(a.add(a)).join());
      V.prototype.initialize = function(x) { this.q = x; };
      out.push(JSON.stringify(a.add(a)));
      print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "returned-forwarded-construct.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [r#"{"x":2501,"y":2,"z":-4997} 5832.5 {"x":0,"y":1,"z":0} {"r":0.5} x,y,z {"q":5002}"#]
    );
}

#[test]
fn planned_constructions_run_forwarded_initializers_and_their_defaults() {
    // One `new` site constructs an initializer constructor, whose plan it allocates from, and
    // forwarding constructors, whose plans hold only with their forwarding, which a getter
    // keeps from resolving: each gets the fields its initializer stores, falsy arguments
    // taking the Number defaults, and a replaced initializer runs in place of the planned
    // one. Expected values are Node's (v26).
    let source = r#"
      var Class = { create: function () { return function () { this.initialize.apply(this, arguments); }; } };
      function A(x) { this.x = x; }
      var B = Class.create();
      B.prototype = { initialize: function (x) { this.y = x + 1; } };
      var C = Class.create();
      C.prototype = { initialize: function (x, y) { this.z = (x ? x : 4); if (!y) y = 0.5; this.w = y; } };
      var D = Class.create();
      D.prototype = Object.defineProperty({}, "initialize", { get: function () { return function (x) { this.d = x; }; } });
      var out = [];
      for (var i = 0; i < 3000; i++) { var o = new [A, B, C, D][i % 4](i % 5, i % 2 ? "s" : ""); if (i > 2995) out.push(JSON.stringify(o)); }
      var falsy = [0, -0, "", NaN, null, undefined, false, 0n];
      for (var i = 0; i < falsy.length; i++) { var c = new C(falsy[i], falsy[i]); out.push(c.z + "/" + c.w); }
      C.prototype.initialize = function (x) { this.v = x; };
      out.push(JSON.stringify(new C(7)));
      print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "planned-forwarded-construct.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"{"x":1} {"y":3} {"z":3,"w":0.5} {"d":4} 4/0.5 4/0.5 4/0.5 4/0.5 4/0.5 4/0.5 4/0.5 4/0.5 {"v":7}"#
        ]
    );
}

#[test]
fn planned_constructions_store_string_literal_fields() {
    // An initializer constructor storing string literals (`this.type = ""`, as acorn's Node
    // does) is planned like one storing number constants: each object gets the literal the
    // body's load yields, and writing one object's field leaves the others. Expected values
    // are Node's (v22).
    let source = r#"
      function N(p, s) { this.type = ""; this.start = s; this.end = 0; this.loc = null; this.label = "name"; }
      function U(s) { this.u = "\u00e9t\u00e9"; this.s = s; this.k = "x"; }
      var out = [], sum = 0;
      for (var i = 0; i < 3000; i++) {
        var n = new N(null, i), u = new U(i);
        sum += n.start + n.type.length + n.label.length + u.u.length;
        if (i % 997 === 0) { n.type = "t" + i; out.push(JSON.stringify(n) + JSON.stringify(u)); }
      }
      var a = new N(1, 2), b = new N(3, 4);
      out.push(a.type === b.type, a.label === "name", Object.keys(a).join(), sum);
      print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "planned-string-fields.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [concat!(
            r#"{"type":"t0","start":0,"end":0,"loc":null,"label":"name"}{"u":"été","s":0,"k":"x"} "#,
            r#"{"type":"t997","start":997,"end":0,"loc":null,"label":"name"}{"u":"été","s":997,"k":"x"} "#,
            r#"{"type":"t1994","start":1994,"end":0,"loc":null,"label":"name"}{"u":"été","s":1994,"k":"x"} "#,
            r#"{"type":"t2991","start":2991,"end":0,"loc":null,"label":"name"}{"u":"été","s":2991,"k":"x"} "#,
            "true true type,start,end,loc,label 4519500"
        )]
    );
}

#[test]
fn lane_constructions_build_like_the_interpreter() {
    // A lane body constructs by the callee's plan: nested and returned constructions, a
    // defaulted field, more fields than an object holds inline and a constructor whose
    // result replaces the receiver build what the interpreter builds.
    let source = r#"
      function sc_Pair(car, cdr) { this.car = car; this.cdr = cdr; }
      function Point(x, y, z) { this.x = x; this.y = y; this.z = z === undefined ? 0 : z; }
      function Wide(a, b, c, d, e, f, g, h, i) { this.a = a; this.b = b; this.c = c; this.d = d; this.e = e; this.f = f; this.g = g; this.h = h; this.i = i; }
      function Odd(v) { if (v > 5) return { boxed: v }; this.v = v; }
      function build(n) { let list = null; for (let i = 0; i < n; i++) list = new sc_Pair(new sc_Pair(i, i * 2), list); return list; }
      function sum(list) { let t = 0; while (list !== null) { t += list.car.car + list.car.cdr; list = list.cdr; } return t; }
      function points(n) { let t = 0; for (let i = 0; i < n; i++) { const p = new Point(i, i + 1); const q = new Point(i, 2, 3); const w = new Wide(i, 1, 2, 3, 4, 5, 6, 7, 8); t += p.x + p.y + p.z + q.z + w.i + w.a; } return t; }
      function odd(n) { let t = 0; for (let i = 0; i < n; i++) { const o = new Odd(i % 10); t += o.v === undefined ? o.boxed : o.v; } return t; }
      function make(i) { return new sc_Pair(i, null); }
      let total = 0;
      for (let r = 0; r < 40; r++) { total += sum(build(500)) + points(200) + odd(100) + make(r).car; }
      globalThis.answer = (total);
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(17472780.0));
}

/// The `source` text of `lane_parser_node_constructions_build_like_the_interpreter`.
const PARSER_NODE_CONSTRUCTIONS_SOURCE: &str = r#"
      function Position(line, col) { this.line = line; this.column = col; }
      Position.prototype.offset = function (n) { return new Position(this.line, this.column + n); };
      function SourceLocation(p, start, end) { this.start = start; this.end = end; if (p.sourceFile !== null) this.source = p.sourceFile; }
      function Node(parser, pos, loc) {
        this.type = ""; this.start = pos; this.end = 0;
        if (parser.options.locations) this.loc = new SourceLocation(parser, loc);
        if (parser.options.ranges) this.range = [pos, 0];
      }
      function finishNodeAt(node, type, pos, loc) { node.type = type; node.end = pos; if (this.options.locations) node.loc.end = loc; if (this.options.ranges) node.range[1] = pos; return node; }
      function Parser(options) { this.options = options; this.sourceFile = options.sourceFile ? "f" : null; this.pos = 0; this.line = 1; }
      Parser.prototype.curPosition = function () { if (this.options.locations) return new Position(this.line, this.pos); };
      Parser.prototype.startNode = function () { return new Node(this, this.pos, this.curPosition()); };
      Parser.prototype.finishNode = function (node, type) { return finishNodeAt.call(this, node, type, this.pos, this.curPosition()); };
      function run(options, n) {
        const p = new Parser(options);
        let t = 0;
        for (let i = 0; i < n; i++) {
          const node = p.startNode();
          p.pos += 3; if (i % 7 === 0) p.line++;
          p.finishNode(node, i & 1 ? "Identifier" : "Literal");
          t += node.end - node.start + node.type.length;
          if (node.loc) t += node.loc.start.column + node.loc.end.line + (node.loc.source ? 1 : 0) + node.loc.start.offset(2).column;
          if (node.range) t += node.range[1];
        }
        return t;
      }
      let total = 0;
      for (let r = 0; r < 8; r++) {
        total += run({ locations: true, ranges: true, sourceFile: r & 1 }, 200);
        total += run({ locations: false, ranges: r % 3 === 0 }, 150);
      }
      globalThis.answer = total;
    "#;

#[test]
fn lane_parser_node_constructions_build_like_the_interpreter() {
    // acorn's node construction: constructors whose fields depend on the parser's options,
    // nested constructions of a location and its positions, prototype methods and a helper
    // run through `Function.prototype.call`. Each of these handlers dispatches its successor
    // as a sibling jump (`become`), so a long run of them stays in one lane frame.
    let run = assert_tier_agrees(
        PARSER_NODE_CONSTRUCTIONS_SOURCE,
        Tier::Full,
        Expect::ENGAGED,
    );
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(1600989.0));
}

/// A forwarded call (`Function.prototype.call`) of a callee with a body crosses into it too.
#[test]
fn forwarded_calls_cross_into_cell_bodies() {
    assert_cell_crossings_match(
        r#"(function () {
      function step(a, b) { let s = 0; for (let i = 0; i < 4; i++) { s = (s + a * i + b) | 0; } return s; }
      let total = 0;
      for (let round = 0; round < 8000; round++) { total = (total + step.call(null, round & 7, round & 3)) & 1048575; }
      globalThis.answer = total;
    })();"#,
    );
}

#[test]
fn class_field_constructions_take_a_plan_and_define_past_prototype_setters() {
    // Base classes whose constant fields precede same-name constructor stores, a class of fields
    // alone and one that adds a field: their constructions allocate from a plan (the fields are
    // the receiver's constant layout, a later store overwriting one in place). A field is a
    // define, so a setter the prototype gains later never runs for it, and a constructor store
    // then writes the own field. Expected values are Node's (v26).
    let source = r#"
      class V { x = 0; y = 0; z = 0; constructor(x, y, z) { this.x = x; this.y = y; this.z = z; } }
      class C { red = 0; green = 0; constructor(r) { this.red = r; this.extra = r + 1; } }
      class K { a = 1; b = "s"; c = null; }
      class S { only = 7; }
      var out = [], s = 0;
      for (var i = 0; i < 3000; i++) { var v = new V(i, 1, 2); s += v.x + v.y + v.z; var c = new C(i); s += c.red + c.green + c.extra; s += new K().a + new S().only; }
      out.push(s, JSON.stringify(new V(1, 2, 3)), Object.keys(new C(5)).join(), JSON.stringify(new K()), JSON.stringify(new S()));
      Object.defineProperty(V.prototype, "y", { set(v) { out.push("setter"); }, get() { return -1; }, configurable: true });
      var w = new V(4, 5, 6); out.push(JSON.stringify(w), w.y);
      Object.defineProperty(K.prototype, "a", { set(v) { out.push("ksetter"); }, configurable: true });
      out.push(JSON.stringify(new K()));
      print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "class-field-plans.js").unwrap();
    vm.execute(&program).unwrap();
    // `C`'s plan (its two fields and the store it adds) outlives the prototype edits of `V`, `K`.
    let planned = vm
        .lane_stack
        .construct_plans
        .iter()
        .any(|plan| !plan.callee.is_undefined() && plan.fields == 3);
    assert!(planned, "the class's constructions allocate from a plan");
    assert_eq!(
        output.borrow().as_slice(),
        [r#"13531500 {"x":1,"y":2,"z":3} red,green,extra {"a":1,"b":"s","c":null} {"only":7} {"x":4,"y":5,"z":6} 5 {"a":1,"b":"s","c":null}"#]
    );
}

#[test]
fn private_field_constructions_take_a_plan_under_their_class_home() {
    // Base classes of private fields alone, defined then stored by the constructor, and two classes
    // of one factory whose names are the same atom under different homes: their constructions
    // allocate from a plan whose shape holds the private keys under the class's home, so each
    // brand check still tells the classes apart and no private key shows. Expected values are Node's (v22).
    let source = r#"
      class V { #x = 0; #y = 0; #z = 0; constructor(x, y, z) { this.#x = x; this.#y = y; this.#z = z; } sum() { return this.#x + this.#y + this.#z; } static has(o) { return #x in o; } }
      class K { #a = 1; #b = "s"; get a() { return this.#a + this.#b; } }
      function mk() { return class { #p = 1; p() { return this.#p; } }; }
      const A = mk(), B = mk();
      var out = [], s = 0;
      for (var i = 0; i < 3000; i++) { var v = new V(i, 1, 2); s += v.sum(); s += new K().a.length; s += new A().p() + new B().p(); }
      out.push(s, JSON.stringify(new V(1, 2, 3)), Object.keys(new V(1, 2, 3)).length, V.has(new V(1, 2, 3)), V.has(new K()), new K().a);
      try { A.prototype.p.call(new B()); } catch (e) { out.push(e.constructor.name); }
      var ne = Object.preventExtensions(new V(1, 1, 1)); out.push(ne.sum());
      out.push(Object.getOwnPropertySymbols(new V(1, 2, 3)).length);
      print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "private-field-plans.js").unwrap();
    vm.execute(&program).unwrap();
    // `V`'s plan: its three private fields, each the constructor's parameter.
    let planned = vm
        .lane_stack
        .construct_plans
        .iter()
        .any(|plan| !plan.callee.is_undefined() && plan.fields == 3);
    assert!(planned, "the private fields' constructions allocate from a plan");
    assert_eq!(
        output.borrow().as_slice(),
        ["4519500 {} 0 true false 1s TypeError 3 0"]
    );
}

#[test]
fn materialized_keeping_activations_forward_the_values_they_kept() {
    // A strict body that reads `arguments` as an object on one branch and forwards it on the other
    // (`KeptArguments::Passes`), applied from a lane past its entry threshold: the native forwarding
    // call leaves the lane with the marker in a register, and the frame it materializes forwards the
    // values passed (moment's `createUTCDate`). Expected values are Node's (v22).
    let source = r#"
      'use strict';
      function u(y) { var d; if (y < 0) { Array.prototype.slice.call(arguments); } else { d = new Date(Date.UTC.apply(null, arguments)); } return d; }
      function parts() { try { return [2019, 0, 1]; } finally {} }
      function fromArray(c) { var i, input = [], cur = parts(); for (i = 0; i < 3 && c._a[i] == null; ++i) { c._a[i] = input[i] = cur[i]; } c._d = (c.u ? u : null).apply(null, input); }
      function mk() { var c = { u: true, _a: [] }; fromArray(c); return c._d.getTime(); }
      var bad = -1;
      for (var i = 0; i < 20; i++) { var t = mk(); if (t !== 1546300800000 && bad < 0) bad = i; }
      print(bad);
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "lane-materialized-keeping.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["-1"]);
}
