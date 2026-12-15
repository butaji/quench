use super::*;
use crate::dispatch_fast::proof::Why;
use quench_runtime::test_host::TestHost;
use std::{cell::RefCell, rc::Rc};
use crate::dispatch_fast::rewrite;

const LEAF_ENTRY_SOURCE: &str = r#"
      function plain(x) { return (x + 1) | 0; }
      function branch(x) { return x < 3 ? x : -x; }
      var bump = (function () { var c = 0; return function () { c = (c + 1) | 0; return c; }; })();
      function method(x) { return (x + this.n) | 0; }
      function setter(x) { this.n = x; }
      globalThis.G0 = 1;
      function readsGlobal(x) { return x + G0; }
      function picks(o, f) { return f ? o.a : o.b; }
      function calls(x) { return plain(x); }
      function Pt(x) { this.x = x; }
      function make(C, x) { return new C(x); }
      function loops(x) { var s = 0; for (var i = 0; i < x; i++) s += i; return s; }
      function args(x) { return arguments.length; }
      class P { #v = 1; read() { return this.#v; } }
      var p = new P(), readP = P.prototype.read;
      for (var i = 0; i < 2; i++) { plain(i); branch(i); bump(); method.call({ n: 1 }, i); setter.call({ n: 1 }, i); readsGlobal(i); picks({ a: 1, b: 2 }, i); calls(i); make(Pt, i); loops(i); args(i); p.read(); }
"#;

#[test]
fn leaf_bodies_take_the_leaf_entry_and_others_activate() {
    // A body of register, capture, `this`, field read and store, global name, construction and
    // returning read records with forward jumps is a leaf (`leaf_body`), whose records read the
    // context or not; a call, a loop, `arguments` or a private read keeps the activation.
    let program = quench_runtime::Engine::specialize(LEAF_ENTRY_SOURCE, "leaf-entries.js").unwrap();
    let mut vm = quench_runtime::test_support::vm(TestHost::default());
    quench_runtime::test_support::execute(&mut vm, &program).unwrap();
    let leaf = |entry: CallEntry| entry.leaf_form() != NOT_LEAF;
    for (name, expected) in [
        ("plain", Some(CallEntry::Leaf)),
        ("branch", Some(CallEntry::Leaf)),
        ("bump", Some(CallEntry::CaptureLeaf)),
        ("method", Some(CallEntry::ThisLeaf)),
        ("setter", Some(CallEntry::ThisLeaf)),
        ("readsGlobal", Some(CallEntry::Leaf)),
        ("picks", Some(CallEntry::Leaf)),
        ("make", Some(CallEntry::Leaf)),
        ("calls", None),
        ("loops", None),
        ("args", None),
        ("readP", None),
    ] {
        let atom = vm.intern_atom(name);
        let callee = vm.own_property(vm.realm.globals, atom).unwrap();
        let entry = vm
            .resolve_script_call_target(&program, callee)
            .map(|target| target.entry);
        match expected {
            Some(expected) => assert!(entry == Some(expected), "{name} is a leaf"),
            None => assert!(!entry.is_some_and(leaf), "{name} is no leaf"),
        }
    }
}

#[test]
fn a_leaf_returning_construction_completes() {
    // `return new V(...)` in a function the lane runs as a leaf, warm, through a forwarding
    // constructor: the construction completes the leaf's activation, as a frame would.
    let source = r#"
      var Class = { create: function () { return function () { this.initialize.apply(this, arguments); }; } };
      var V = Class.create();
      V.prototype = { initialize: function (x, y) { this.x = x; this.y = y; } };
      function make(i) { return new V(i, 2); }
      function run(n) { var s = 0; for (var i = 0; i < n; i++) { var v = make(i); s += v.x + v.y; } return s; }
      function warm() { for (var k = 0; k < 40; k++) { run(300); } }
      warm();
      print(run(10));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = quench_runtime::test_support::vm(TestHost::writing_to(output.clone()));
    let program =
        quench_runtime::Engine::specialize(source, "leaf-returning-construct.js").unwrap();
    quench_runtime::test_support::execute(&mut vm, &program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["65"]);
}

#[test]
fn leaf_plan_follows_record_changes() {
    use quench_runtime::vm::engine_types::{
        LaneRow, LeafReadClass, RecordDraft, SpecializedRegion,
    };
    for feedback in [false, true] {
        let records = SpecializedRegion::new(
            Box::new(std::array::from_fn::<_, 3, _>(|_| RecordDraft::blank())),
            feedback,
        );
        let rejected = LeafReadClass::None;
        let accepted = LeafReadClass::ForwardOwnHolder;
        assert_eq!(records.leaf_class(|| rejected), rejected);
        rewrite::region::<rewrite::Install>(&records, 2, LaneRow::NONE, rewrite::UNCONDITIONAL);
        assert_eq!(records.leaf_class(|| panic!("unrelated change")), rejected);
        rewrite::region::<rewrite::Install>(&records, 1, LaneRow::NONE, rewrite::UNCONDITIONAL);
        assert_eq!(records.leaf_class(|| accepted), accepted);
        assert_eq!(records.leaf_class(|| panic!("unchanged plan")), accepted);
        // SAFETY: the first record belongs to this view and has no live handler references.
        unsafe { rewrite::live::<rewrite::Install>(records.base(), records.base(), LaneRow::NONE, rewrite::UNCONDITIONAL) };
        assert_eq!(records.leaf_class(|| rejected), rejected);
    }
}

#[test]
fn region_feedback_and_entry_plan_are_disjoint() {
    use quench_runtime::vm::engine_types::{
        LaneRow, LeafReadClass, OperandKinds, RecordDraft, SpecializedRegion,
    };
    let records =
        SpecializedRegion::new(Box::new([RecordDraft::blank(), RecordDraft::blank()]), true);
    let first = records.operands(0).unwrap();
    let second = records.operands(1).unwrap();
    first.set(OperandKinds::DENSE);
    second.set(OperandKinds::TYPED);
    records.leaf_class(|| LeafReadClass::None);
    rewrite::region::<rewrite::Install>(&records, 0, LaneRow::NONE, rewrite::UNCONDITIONAL);
    assert_eq!(first.get(), OperandKinds::DENSE);
    assert_eq!(second.get(), OperandKinds::TYPED);
    assert!(records.operands(records.len()).is_none());
}

#[test]
fn a_polymorphic_forwarder_observes_method_and_prototype_changes() {
    let source = r#"
        function run(x) { return this.item.get(x); }
        function via(h, x) { return h.run(x); }
        const p = {get(x) { return this.x + x; }};
        const q = {get(x) { return this.y - x; }};
        const a = Object.assign(Object.create(p), {x: 7});
        const b = Object.assign(Object.create(q), {y: 13});
        const h = {run, item: a};
        let total = 0;
        for (let i = 0; i < 1000; i++) {
            h.item = (i & 1) ? b : a;
            total += via(h, 2);
        }
        print(total);
        q.get = function (x) { return this.y * x; };
        print(via(h, 2));
        let reads = 0;
        Object.defineProperty(q, 'get', {get() { reads++; return p.get; }});
        b.x = 11;
        print(via(h, 2)); print(reads);
        Object.setPrototypeOf(b, {get() { throw 'changed'; }});
        try { via(h, 2); } catch (e) { print(e); }
    "#;
    assert_interpreter_output(source, &["10000", "26", "13", "1", "changed"]);
}

#[test]
fn returning_calls_preserve_captures_receivers_and_exceptions() {
    let source = r#"
        function forward(f, x) { return f(x); }
        function mk(n) { return function(x) { return (x + n) | 0; }; }
        const receiver = {n: 7, a(x) { return this.n + x; }, b(x) { return this.n - x; }};
        function invoke(o, x) { return o.f(x); }
        function plus(x) { return x + 1; }
        function other(x) { return x >= 0 ? x + 3 : 0; }
        function many(x, y, z, a, b) { return x + y + z + a + b; }
        function spread(f) { return f(1, 2, 3, 4, 5); }
        function strict(f, x) { 'use strict'; return f(x); }
        const fs = [plus, mk(5), other, mk(9)];
        let sum = 0;
        for (let i = 0; i < 20000; i++) {
            receiver.f = i & 1 ? receiver.a : receiver.b;
            sum += forward(fs[i & 3], i) + invoke(receiver, i)
                 + spread(many) + strict(fs[(i + 1) & 3], i);
        }
        print(sum);
        try { forward(() => { throw "ok"; }, 1); } catch (e) { print(e); }
    "#;
    assert_interpreter_output(source, &["400610000", "ok"]);
}

#[test]
fn prototype_reads_survive_full_hint_slots_and_replacement() {
    let source = r#"
        const parents = [], items = [];
        for (let k = 0; k < 6; k++) {
            const parent = { m() { return this.x + k; } };
            parents.push(parent);
            const item = Object.create(parent);
            item.x = 10;
            items.push(item);
        }
        function read(o) { return o.m(); }
        function round() {
            let sum = 0;
            for (let n = 0; n < 300; n++) {
                for (const item of items) sum += read(item);
            }
            return sum;
        }
        print(round());
        parents[3].m = function () { return 100; };
        print(round());
        let reads = 0;
        Object.defineProperty(parents[1], 'm', {get() { reads++; return parents[0].m; }});
        Object.setPrototypeOf(items[4], parents[3]);
        items[2].m = function () { return -1; };
        print(round());
        print(reads);
    "#;
    assert_interpreter_output(source, &["22500", "48600", "70200", "300"]);
}

#[test]
fn own_reads_follow_changes_to_a_watched_prototype() {
    let source = r#"
        const proto = {field: 7};
        const twin = {field: 11};
        const inherited = Object.create(proto);
        function sum(obj) {
            let s = 0;
            for (let i = 0; i < 500; i++) {
                const x = obj.field;
                s += x;
            }
            return s;
        }
        function warm(o) { return o.field; }
        for (let i = 0; i < 500; i++) warm(inherited);
        print(sum(proto));
        print(sum(twin));
        proto.field = 5;
        print(sum(proto));
        let hits = 0;
        Object.defineProperty(proto, "field", {
            get() { hits++; return this === proto ? 2 : 3; }
        });
        print(sum(proto));
        print(sum(inherited));
        print(hits);
    "#;
    assert_interpreter_output(source, &["3500", "5500", "2500", "1000", "1500", "1000"]);
}

fn assert_interpreter_output(source: &str, expected: &[&str]) {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = quench_runtime::test_support::vm(TestHost::writing_to(output.clone()));
    let program = quench_runtime::Engine::specialize(source, "forward.js").unwrap();
    quench_runtime::jit_mode::with_mode(quench_runtime::DepthCap::NO_JIT, || {
        quench_runtime::test_support::execute(&mut vm, &program)
    })
    .unwrap();
    assert_eq!(output.borrow().as_slice(), expected);
}
