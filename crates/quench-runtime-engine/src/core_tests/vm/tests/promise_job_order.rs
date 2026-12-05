//! VM regressions: promise job order.

use super::*;

/// The `source` text of `promise_jobs_run_short_handlers_in_the_lane_as_frames_would`.
const PROMISE_JOBS_RUN_SHORT_HANDLERS_IN_THE_LANE_AS_FRAMES_WOULD_SOURCE: &str = r#"
      const gc = $262.gc;
      const out = [];
      let c = 0;
      const count = () => { c++; };
      const add = (v) => v + 1;
      const thrower = (v) => { if (v % 3 === 0) throw new Error("t" + v); return v; };
      function tail(v) { return add(v * 2); }
      function sloppyThis() { return this === globalThis; }
      function strictThis() { "use strict"; return this === undefined; }
      function argc() { return arguments.length; }
      const collect = (v) => { if (v % 4 === 0) gc(); return [v]; };
      const thenable = (v) => ({ then(resolve) { out.push("then" + v); resolve(v * 10); } });
      async function asyncHandler(v) { await null; return v + 0.5; }
      function* gen() { yield 1; }
      class K {}
      for (let i = 0; i < 12; i++) {
        const p = Promise.resolve(i);
        p.then(count);
        p.then(add).then((v) => out.push("a" + v));
        p.then(thrower).then((v) => out.push("ok" + v), (e) => out.push(e.message));
        p.then(tail).then((v) => out.push("t" + v));
        p.then(sloppyThis).then((v) => out.push(v ? "S" : "s"));
        p.then(strictThis).then((v) => out.push(v ? "U" : "u"));
        p.then(argc).then((v) => out.push("n" + v));
        p.then(collect).then((v) => out.push("g" + v[0]));
        p.then(thenable).then((v) => out.push("th" + v));
        p.then(asyncHandler).then((v) => out.push("as" + v));
        p.then(gen).then((g) => out.push("gen" + g.next().value));
        p.then(K).catch((e) => out.push(e.constructor.name));
        Promise.reject(i).then(null, (r) => out.push("r" + r));
      }
      let last = Promise.resolve();
      for (let k = 0; k < 10; k++) last = last.then(() => {});
      last.then(() => {
        let hash = 0;
        const text = out.join(",");
        for (let k = 0; k < text.length; k++) hash = (hash * 31 + text.charCodeAt(k)) | 0;
        print(c + "|" + out.length + "|" + hash + "|" + out.slice(0, 16).join(",") + "|" + out.slice(-6).join(","));
      });
    "#;

#[test]
fn promise_jobs_run_short_handlers_in_the_lane_as_frames_would() {
    // Reaction handlers a job calls run their bodies in the lane from their first
    // instruction (`Vm::run_frame_from_lane`, `LaneView::returns_from_entry`) once their
    // deferred runs complete: returns, throws, a returned call's completion, `this` and
    // `arguments`, collections, thenables, async, generator and class handlers, and job order
    // stay as Node runs them (expected output from Node 22).
    let source = PROMISE_JOBS_RUN_SHORT_HANDLERS_IN_THE_LANE_AS_FRAMES_WOULD_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
    vm.execute(&Engine::specialize(source, "lane-promise-jobs.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "12|156|314161342|r0,r1,r2,r3,r4,r5,r6,r7,r8,r9,r10,r11,a1,t0,t1,S|as6.5,as7.5,as8.5,as9.5,as10.5,as11.5"
        ]
    );
}

/// The `source` text of `promise_jobs_keep_order_errors_and_species_across_redefinitions`.
const PROMISE_JOBS_KEEP_ORDER_ERRORS_AND_SPECIES_ACROSS_REDEFINITIONS_SOURCE: &str = r#"
      const gc = $262.gc;
      const out = [];
      let count = 0;
      const h = () => { count++; };
      function warm(rounds) {
        for (let i = 0; i < rounds; i++) {
          const p = Promise.resolve(i);
          for (let k = 0; k < 50; k++) p.then(h);
          p.then((v) => { if (v % 7 === 0) gc(); if (v % 5 === 0) throw new Error("t" + v); return v; })
            .then((v) => out.push("v" + v), (e) => out.push(e.message));
        }
      }
      async function run() {
        warm(30);
        out.push("a0");
        await null;
        out.push("a1");
        Promise.resolve().then(() => out.push("j1"));
        await undefined;
        out.push("a2");
        class Sub extends Promise {}
        const plain = Promise.resolve(1);
        out.push(plain.then(h) instanceof Sub);
        const desc = Object.getOwnPropertyDescriptor(Promise, Symbol.species);
        Object.defineProperty(Promise, Symbol.species, { get() { return Sub; }, configurable: true });
        out.push("species " + (plain.then(h) instanceof Sub));
        Object.defineProperty(Promise, Symbol.species, desc);
        out.push("restored " + (plain.then(h) instanceof Sub));
        Promise.prototype.constructor = Sub;
        out.push("ctor " + (plain.then(h) instanceof Sub));
        Promise.prototype.constructor = Promise;
        out.push("ctor back " + (plain.then(h) instanceof Sub));
        const own = Promise.resolve(2);
        own.constructor = Sub;
        out.push("own " + (own.then(h) instanceof Sub) + " " + (plain.then(h) instanceof Sub));
        warm(10);
        const then = Promise.prototype.then;
        Promise.prototype.then = function (f, r) { out.push("patched"); return then.call(this, f, r); };
        await { then(resolve) { out.push("thenable"); resolve(); } };
        await Promise.resolve(3);
        await Promise.resolve().then(() => Promise.resolve(5)).then((v) => out.push("resolved " + v));
        plain.then(() => out.push("direct"));
        Promise.prototype.then = then;
        await Promise.resolve(4);
        out.push("count " + count);
      }
      run().then(() => {
        let hash = 0;
        const text = out.join(",");
        for (let k = 0; k < text.length; k++) hash = (hash * 31 + text.charCodeAt(k)) | 0;
        print(out.length + "|" + hash + "|" + out.slice(0, 6).join(",") + "|" + out.filter((x) => !/^[vt]\d/.test(x)).join(","));
      });
    "#;

#[test]
fn promise_jobs_keep_order_errors_and_species_across_redefinitions() {
    // Reaction jobs and `then` registrations after their species proof holds: job order across
    // `then` and `await`, thrown handlers, collections inside jobs, and redefinitions of
    // `Promise[@@species]`, `Promise.prototype.constructor`, an own `constructor` and
    // `Promise.prototype.then` after warm-up, each retiring the proof (expected output from
    // Node 22).
    let source = PROMISE_JOBS_KEEP_ORDER_ERRORS_AND_SPECIES_ACROSS_REDEFINITIONS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
    vm.execute(&Engine::specialize(source, "promise-job-redefinitions.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "58|-79309871|a0,a1,t0,v1,v2,v3|a0,a1,j1,a2,false,species true,restored false,ctor true,ctor back false,own true false,thenable,patched,patched,patched,resolved 5,patched,direct,count 2007"
        ]
    );
}

#[test]
fn lane_settled_async_calls_keep_their_promises_and_job_order() {
    // Non-suspending async callees run as settling lane activations
    // (`Completion::SettlesPromise`): returns, throws, thenables, an impure `then` read
    // (settled in the materialized frame), nested and returned calls, native callbacks that
    // collect, and reaction order stay as the general loop's settled frames make them.
    let source = r#"
      const out = [];
      async function value(x) { return x; }
      async function thrower(x) { if (x & 1) throw new Error("boom" + x); return "ok"; }
      const thenableObject = { then(resolve) { resolve(70); } };
      async function thenable(x) { return thenableObject; }
      const tricky = { x: 5 };
      Object.defineProperty(tricky, "then", { get() { out.push("then" + out.length); return undefined; } });
      async function getterThen(x) { return tricky; }
      async function nested(x) { return value(x + 1); }
      async function collects(xs) { return xs.map((x) => { $262.gc(); return x * 2; }).join(""); }
      function returnsCall(x) { return value(x); }
      function drive(i) {
        return [value(i), thrower(i).catch((e) => e.message), thenable(i), getterThen(i).then((o) => o.x),
          nested(i), collects([i, i]), returnsCall(i)];
      }
      const order = [];
      const all = [];
      for (let i = 0; i < 40; i++) {
        all.push(...drive(i));
        value(i).then(() => order.push("a"));
        Promise.resolve().then(() => order.push("b"));
      }
      Promise.all(all).then((values) => { const text = values.join(","); let hash = 0; for (let k = 0; k < text.length; k++) hash = (hash * 31 + text.charCodeAt(k)) | 0; print(values.slice(0, 14).join(",") + "|" + values.length + ":" + hash + "|" + out.length + ":" + out.slice(-2).join(",") + "|" + order.join("").slice(0, 8)); });
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
    vm.execute(&Engine::specialize(source, "lane-settled-async.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["0,ok,70,5,1,00,0,1,boom1,70,5,2,22,1|280:-1226768622|40:then38,then39|abababab"]
    );
}

/// The `source` text of `lane_awaited_settled_calls_resume_as_their_promises_would`.
const LANE_AWAITED_SETTLED_CALLS_RESUME_AS_THEIR_PROMISES_WOULD_SOURCE: &str = r#"
      const out = [];
      async function prim(x) { return x; }
      async function none() { }
      async function obj(x) { return { v: x }; }
      async function thenable(x) { return { then(r) { out.push("then" + x); r("T" + x); } }; }
      async function thrower(x) { throw new Error("boom" + x); }
      async function inner(x) { return Promise.resolve("in" + x); }
      async function nested(x) { return await prim(x + 1); }
      async function step(i) {
        out.push("s" + i);
        const a = await prim(i);
        await none();
        const o = await obj(i);
        const t = await thenable(i);
        let e = "";
        try { await thrower(i); } catch (error) { e = error.message; }
        const n = await nested(i);
        const r = await inner(i);
        const p = prim(i * 10);
        const q = await p;
        out.push([a, o.v, t, e, n, r, q, p instanceof Promise].join(":"));
        return a;
      }
      async function ticks(tag) { for (let k = 0; k < 12; k++) { await undefined; out.push(tag + k); } }
      const done = [];
      for (let i = 0; i < 40; i++) {
        done.push(step(i));
        Promise.resolve().then(() => out.push("p" + i)).then(() => out.push("q" + i));
      }
      done.push(ticks("t"));
      Promise.all(done).then((values) => { const text = out.join(","); let hash = 0; for (let k = 0; k < text.length; k++) hash = (hash * 31 + text.charCodeAt(k)) | 0; print(values.length + "|" + out.length + ":" + hash + "|" + out.slice(40, 52).join(",") + "|" + out.slice(-3).join(",")); });
    "#;

#[test]
fn lane_awaited_settled_calls_resume_as_their_promises_would() {
    // A settling call whose result only the `await` after it reads makes its promise only
    // where something could observe it: primitive, object, thenable and promise returns,
    // throws, nested awaits and a kept promise resume in the order Node's do (expected
    // output from Node 22).
    let source = LANE_AWAITED_SETTLED_CALLS_RESUME_AS_THEIR_PROMISES_WOULD_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-awaited-settled.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "41|212:887089116|p0,p1,p2,p3,p4,p5,p6,p7,p8,p9,p10,p11|38:38:T38:boom38:39:in38:380:true,39:39:T39:boom39:40:in39:390:true,t11"
        ]
    );
}

/// The `source` text of `promise_resolution_reads_then_as_get_would`.
const PROMISE_RESOLUTION_READS_THEN_AS_GET_WOULD_SOURCE: &str = r#"
      const log = [];
      const L = (s) => log.push(String(s));
      let reads = 0;
      const getterThenable = { get then() { reads++; L("getter read " + reads); return (r) => r("G"); } };
      Promise.resolve().then(() => getterThenable).then((v) => L("getter value " + v + " reads " + reads));
      const proxied = new Proxy({}, { get(t, k) { L("proxy get " + String(k)); return k === "then" ? (r) => r("P") : undefined; } });
      Promise.resolve().then(() => proxied).then((v) => L("proxy value " + v));
      const own = Promise.resolve("own");
      own.then = function (f, r) { L("own then"); return Promise.prototype.then.call(this, f, r); };
      Promise.resolve().then(() => own).then((v) => L("own value " + v));
      const plainObj = { a: 1 };
      Promise.resolve().then(() => plainObj).then((v) => L("plain value " + v.a));
      const thenNull = { then: null };
      Promise.resolve().then(() => thenNull).then((v) => L("then null " + (v === thenNull)));
      Object.prototype.then = undefined;
      Promise.resolve().then(() => ({ b: 2 })).then((v) => L("proto then undefined " + v.b));
      delete Object.prototype.then;
      class Sub extends Promise {}
      const sub = Sub.resolve("sub");
      Promise.resolve().then(() => sub).then((v) => L("sub value " + v));
      let throwingReads = 0;
      const throwing = { get then() { throwingReads++; throw new Error("then threw"); } };
      Promise.resolve().then(() => throwing).then(null, (e) => L("throwing " + e.message + " " + throwingReads));
      new Promise((r) => r(getterThenable)).then((v) => L("ctor getter " + v + " " + reads));
      Promise.resolve().then(() => L("tick1")).then(() => L("tick2")).then(() => L("tick3")).then(() => L("tick4"));
      Promise.resolve().then(() => 0).then(() => 0).then(() => 0).then(() => 0).then(() => 0).then(() => 0).then(() => print(log.join("|")));
    "#;

#[test]
fn promise_resolution_reads_then_as_get_would() {
    // Resolving with an object reads its `then` once: plain data through its shape proof,
    // getters, proxies, throwing getters, own and inherited `then`s and subclass promises
    // through [[Get]], in the order Node's jobs run (expected output from Node 22).
    let source = PROMISE_RESOLUTION_READS_THEN_AS_GET_WOULD_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "then-reads.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "getter read 1|getter read 2|proxy get then|tick1|own then|plain value 1|then null true|proto then undefined 2|throwing then threw 1|ctor getter G 2|tick2|getter value G reads 2|proxy value P|tick3|own value own|sub value sub|tick4"
        ]
    );
}
