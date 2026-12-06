//! VM regressions: lane learned receivers.

use super::*;

#[test]
fn hot_loops_keep_planned_receivers_as_their_fields_and_allocate_them_where_needed() {
    // A loop's `new Pair(...)` whose result only has its fields read is its field values
    // (`lane_region::virtual_objects`); a branch with the receiver live, a read of a field the
    // plan does not name, a leave and a prototype setter added mid-run each see the object
    // the construction would have made.
    let source = r#"
      class Pair { constructor(x, y) { this.x = x; this.y = y; } }
      class K { constructor(a) { this.a = a; this.k = 7; } }
      function kept(n) { var s = 0; for (var i = 0; i < n; i++) { const p = new Pair(i, 3); s = (s + p.x + p.y) | 0; } return s; }
      function escapes(n) { var out = [], s = 0; for (var i = 0; i < n; i++) { const p = new Pair(i, i + 1); if (i % 97 === 0) out.push(p); s = (s + p.y) | 0; }
        return [s, out.length, out[3].x, out[3].y, out[3] instanceof Pair, Object.keys(out[3]).join()].join(); }
      function other(n) { var s = 0; for (var i = 0; i < n; i++) { const p = new Pair(i, 2); s = (s + p.x + (p.z === undefined ? 1 : 0)) | 0; } return s; }
      function constant(n) { var s = 0; for (var i = 0; i < n; i++) { const p = new K(i); s = (s + p.a + p.k) | 0; } return s; }
      function missing(n) { var s = 0; for (var i = 0; i < n; i++) { const p = new Pair(i); s = (s + p.x + (p.y === undefined ? 5 : 0)) | 0; } return s; }
      function overflow(n) { var s = 0; for (var i = 0; i < n; i++) { const p = new Pair(i * 100000, 3); s = s + p.x + p.y; } return s; }
      function setter(n) { var s = 0; for (var i = 0; i < n; i++) {
          if (i === n - 50) Object.defineProperty(Pair.prototype, 'y', { set(v) { this._y = v * 2; }, get() { return this._y; }, configurable: true });
          const p = new Pair(i, 1); s = (s + p.x + p.y) | 0; }
        delete Pair.prototype.y; return s; }
      var out = [];
      for (var k = 0; k < 3; k++) { out.push(kept(20000), escapes(20000), other(20000), constant(20000), missing(20000), overflow(20000), setter(20000)); }
      print(out.join(";"));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "kept-receivers.js").unwrap();
    vm.execute(&program).unwrap();
    let round = "200050000;200010000,207,291,292,true,x,y;200010000;200130000;200090000;19999000060000;200010050";
    assert_eq!(
        output.borrow().as_slice(),
        [[round, round, round].join(";")]
    );
}

#[test]
fn hot_loops_keep_function_constructed_receivers_as_their_fields() {
    // The same kept-receiver program as `hot_loops_keep_planned_receivers_...`, with the
    // constructors written as plain functions (sloppy, a global binding) rather than classes:
    // a loop's `new Pair(...)` whose result only has its fields read must keep its field values
    // (`lane_region::virtual_objects`) as a class's does, and print the same results.
    let source = r#"
      function Pair(x, y) { this.x = x; this.y = y; }
      function K(a) { this.a = a; this.k = 7; }
      function kept(n) { var s = 0; for (var i = 0; i < n; i++) { const p = new Pair(i, 3); s = (s + p.x + p.y) | 0; } return s; }
      function escapes(n) { var out = [], s = 0; for (var i = 0; i < n; i++) { const p = new Pair(i, i + 1); if (i % 97 === 0) out.push(p); s = (s + p.y) | 0; }
        return [s, out.length, out[3].x, out[3].y, out[3] instanceof Pair, Object.keys(out[3]).join()].join(); }
      function other(n) { var s = 0; for (var i = 0; i < n; i++) { const p = new Pair(i, 2); s = (s + p.x + (p.z === undefined ? 1 : 0)) | 0; } return s; }
      function constant(n) { var s = 0; for (var i = 0; i < n; i++) { const p = new K(i); s = (s + p.a + p.k) | 0; } return s; }
      function missing(n) { var s = 0; for (var i = 0; i < n; i++) { const p = new Pair(i); s = (s + p.x + (p.y === undefined ? 5 : 0)) | 0; } return s; }
      function overflow(n) { var s = 0; for (var i = 0; i < n; i++) { const p = new Pair(i * 100000, 3); s = s + p.x + p.y; } return s; }
      function setter(n) { var s = 0; for (var i = 0; i < n; i++) {
          if (i === n - 50) Object.defineProperty(Pair.prototype, 'y', { set(v) { this._y = v * 2; }, get() { return this._y; }, configurable: true });
          const p = new Pair(i, 1); s = (s + p.x + p.y) | 0; }
        delete Pair.prototype.y; return s; }
      var out = [];
      for (var k = 0; k < 3; k++) { out.push(kept(20000), escapes(20000), other(20000), constant(20000), missing(20000), overflow(20000), setter(20000)); }
      print(out.join(";"));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "function-receivers.js").unwrap();
    vm.execute(&program).unwrap();
    let round = "200050000;200010000,207,291,292,true,x,y;200010000;200130000;200090000;19999000060000;200010050";
    assert_eq!(
        output.borrow().as_slice(),
        [[round, round, round].join(";")]
    );
}

#[test]
fn a_construction_that_ends_a_branch_builds_the_receiver_its_join_reads() {
    // `inner = new P(..)` as the last instruction of a branch, joined with `inner = null`,
    // then passed on (JetStream earley-boyer's `rewrite_args_nboyer`): the join reads the
    // object the construction made, never a receiver kept as its fields.
    let source = r#"
      function P(car, cdr) { this.car = car; this.cdr = cdr; }
      function ra(lst) { if (lst === null) return null; var l2 = lst.cdr; var inner;
        if (l2 === null) inner = null; else inner = new P(l2.car, ra(l2.cdr)); return new P(lst.car, inner); }
      function list(n) { var l = null; for (var i = n; i > 0; i--) l = new P(i, l); return l; }
      function sum(l) { var s = 0; while (l !== null) { s += l.car; l = l.cdr; } return s; }
      var total = 0;
      for (var k = 0; k < 3000; k++) total += sum(ra(list(7)));
      print(total);
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "branch-construct.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["84000"]);
}

const LEARNED_RECEIVERS_SOURCE: &str = r#"
        const out = [];
        globalThis.keep = [];
        function Plain(a, b) { this.a = a; this.b = b; this.c = a + b; this.d = 0.5; this.e = "e"; this.f = null; }
        let p; for (let i = 0; i < 3000; i++) { p = new Plain(i, 1.5); if (i % 100 === 0) keep.push(p); }
        out.push(Object.keys(p).join(""), p.a + p.b + p.c + p.d);
    "#;

const LEARNED_RECEIVERS_OTHERS: &str = r#"
        const seen = [];
        Object.defineProperty(Plain.prototype, "e", { set(v) { seen.push(v); }, get() { return "proto"; }, configurable: true });
        const q = new Plain(1, 2);
        out.push(Object.keys(q).join(""), q.e, seen.join(""), q.hasOwnProperty("e"));
        function RO(k) { this.a = typeof k; this.b = 2; this.c = 3; this.d = 4; }
        for (let i = 0; i < 3000; i++) new RO(i);
        Object.defineProperty(RO.prototype, "c", { value: "ro", writable: false });
        const r = new RO(1);
        out.push(Object.keys(r).join(""), r.c);
        class ROS { constructor(k) { this.a = typeof k; this.b = 2; this.c = 3; this.d = 4; } }
        for (let i = 0; i < 3000; i++) new ROS(i);
        Object.defineProperty(ROS.prototype, "b", { value: 0, writable: false });
        try { new ROS(1); out.push("no"); } catch (e) { out.push(e instanceof TypeError); }
        function FZ(k) { this.a = typeof k; this.b = 2; this.c = 3; this.x = 9; }
        for (let i = 0; i < 3000; i++) new FZ(i);
        FZ.prototype.x = 0; Object.freeze(FZ.prototype);
        const fz = new FZ(1);
        out.push(Object.keys(fz).join(""), fz.x);
        function NX(k) { this.a = typeof k; this.b = 2; this.c = 3; }
        for (let i = 0; i < 3000; i++) new NX(i);
        Object.preventExtensions(NX.prototype);
        out.push(Object.keys(new NX(1)).join(""));
        function PX(k) { this.a = typeof k; this.b = 2; this.c = 3; this.d = 4; }
        for (let i = 0; i < 3000; i++) new PX(i);
        const traps = [];
        Object.setPrototypeOf(PX.prototype, new Proxy({}, { set(t, k, v, recv) { traps.push(k); return Reflect.set(t, k, v, recv); } }));
        const px = new PX(1);
        out.push(traps.join(""), Object.keys(px).join(""));
        class Base { constructor(n) { this.a = typeof n; this.b = n; this.c = n; } }
        class Derived extends Base { constructor(n) { super(n); this.d = n; this.e = n; } }
        let dv; for (let i = 0; i < 3000; i++) { new Base(i); dv = new Derived(i); }
        out.push(Object.keys(dv).join(""), Object.getPrototypeOf(dv) === Derived.prototype, dv.e);
        function RT(k) { this.a = typeof k; this.b = 2; this.c = 3; if (k) return { other: k }; this.d = 4; }
        let rt; for (let i = 0; i < 3000; i++) rt = new RT(i % 2);
        out.push(JSON.stringify(rt), JSON.stringify(new RT(0)));
        let partial;
        function TH(k) { this.a = typeof k; this.b = 2; if (k) { partial = this; throw new Error("x"); } this.c = 3; this.d = 4; this.e = 5; }
        for (let i = 0; i < 3000; i++) new TH(0);
        try { new TH(1); } catch (e) {}
        partial.z = 26;
        out.push(Object.keys(partial).join(""), partial.z + partial.b);
        function DL(k) { this.a = typeof k; this.b = 2; this.c = 3; delete this.b; Object.defineProperty(this, "g", { get() { return 7; }, enumerable: true, configurable: true }); this.e = 5; this.f = 6; }
        let dl; for (let i = 0; i < 3000; i++) dl = new DL(i);
        out.push(Object.keys(dl).join(""), dl.g + dl.e + dl.f, "b" in dl);
        function PE(k) { this.a = typeof k; this.b = 2; this.c = 3; Object.preventExtensions(this); this.d = 4; }
        let pe; for (let i = 0; i < 3000; i++) pe = new PE(i);
        out.push(Object.keys(pe).join(""));
        class CF { a = 1; b = "x"; c = null; d; constructor(v) { this.e = v; this.f = v * 2; } }
        let cf; for (let i = 0; i < 3000; i++) cf = new CF(i);
        out.push(Object.keys(cf).join(""), cf.f, cf.d === undefined);
        class OB { a = 1; b = Object.keys(this).join(""); c = 3; d = 4; }
        let ob; for (let i = 0; i < 3000; i++) ob = new OB();
        out.push(ob.b, Object.keys(ob).join(""));
        function NT(k) { this.a = typeof k; this.b = 2; this.c = 3; }
        function Other() {}
        Other.prototype.tag = "o";
        let nt; for (let i = 0; i < 3000; i++) nt = Reflect.construct(NT, [i], Other);
        out.push(nt.tag, Object.keys(nt).join(""), nt instanceof NT);
        function CP(k) { this.a = typeof k; this.b = 2; this.c = 3; }
        for (let i = 0; i < 3000; i++) new CP(i);
        CP.prototype = { kind: "new" };
        const cp = new CP(1);
        out.push(cp.kind, Object.keys(cp).join(""));
        globalThis.wides = [];
        function Wide(n) { this.f0 = n; this.f1 = n + 1; this.f2 = n + 2; this.f3 = 0.5; this.f4 = typeof n; this.f5 = null; this.f6 = n * 2; this.f7 = true; this.f8 = n; this.f9 = n; this.f10 = n; this.f11 = n + 0.25; }
        let w; for (let i = 0; i < 3000; i++) { w = new Wide(i); if (i % 10 === 0) wides.push(w); }
        out.push(Object.keys(w).length, w.f11 + w.f6);
        print(out.join(" "));
    "#;

const LEARNED_RECEIVERS_AFTER: &str = r#"
        const ok = keep.length === 30 && keep.every((o, k) => o.a === k * 100 && o.c === k * 100 + 1.5 && Object.keys(o).join("") === "abcdef")
            && wides.length === 300 && wides.every((o, k) => o.f11 === k * 10 + 0.25 && o.f6 === k * 20 && o.f4 === "number" && Object.keys(o).length === 12);
        for (const o of keep) o.g = 1;
        let more; for (let i = 0; i < 3000; i++) more = new Plain(i, 2);
        print([ok, keep.every(o => o.g === 1 && Object.keys(o).join("") === "abcdefg"), Object.keys(more).join(""), more.c].join(" "));
    "#;

const LEARNED_RECEIVERS_EXPECTED: &str = concat!(
    "abcdef 6001.5 abcdf proto e false abd ro true abc 0 abc abcd abcd abcde true 2999 ",
    "{\"other\":1} {\"a\":\"number\",\"b\":2,\"c\":3,\"d\":4} abz 28 acgef 18 false abc ",
    "abcdef 5998 true a abcd o abc false new abc 12 8997.25",
);

fn assert_plain_learned_slots(vm: &mut Vm) {
    // The previous receiver, complete, is what the next one learns from.
    let plain = vm.intern_atom("Plain");
    let plain = vm.own_property(vm.core.realm.globals, plain).unwrap();
    assert_eq!(vm.learned_receiver_slots(plain), Some(6));
}

/// Later Scripts of the same realm: `Vm::execute` installs a fresh realm for each program. The
/// other constructors run after the first's count is read, since one could take its entry. After
/// collections, which evacuate the reserved runs of the survivors and restart the sampling, the
/// survivors keep their values and take more adds.
fn run_later_scripts(vm: &mut Vm, program: &quench_runtime::ResidualProgram) {
    vm.eval_script_source(
        program,
        LEARNED_RECEIVERS_OTHERS,
        "learned-receivers-others.js",
    )
    .unwrap();
    vm.collect_slow(program, false);
    vm.collect_slow(program, true);
    vm.eval_script_source(
        program,
        LEARNED_RECEIVERS_AFTER,
        "learned-receivers-after.js",
    )
    .unwrap();
}

#[test]
fn learned_receivers_keep_construction_semantics() {
    // Constructors whose receivers are learned to reach more values than the inline slots hold
    // (`preshaped_receiver`'s slack tracking) take a reserved run, and every add still runs the
    // full assignment or define: setters, read-only and frozen names, a non-extensible
    // prototype, a Proxy in the chain, `super()`, a returned object, a throw midway, deletes and
    // redefinitions, `preventExtensions`, class fields, another `new.target` and a replaced
    // `prototype` each keep their semantics. Each body has a store no construct plan models
    // (`typeof`, a sum of two parameters), so its receiver is allocated empty.
    let program = Engine::specialize(LEARNED_RECEIVERS_SOURCE, "learned-receivers.js").unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        if mode == quench_runtime::ExecutionMode::Interpreted {
            assert_plain_learned_slots(&mut vm);
        }
        run_later_scripts(&mut vm, &program);
        assert_eq!(
            output.borrow().as_slice(),
            [LEARNED_RECEIVERS_EXPECTED, "true true abcdf 3001"]
        );
    }
}
