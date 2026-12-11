//! The retention cases: one script per closure shape, with the objects each keeps alive.

use super::*;

pub(super) const CASES: &[Case] = &[
    Case {
        name: "user_example",
        source: r#"
            function heavyTask() {
              const massiveData = new Array(1_000_000).fill("data");
              weak.massiveData = new WeakRef(massiveData);
              return function () { return massiveData.length; };
            }
            function make() { return heavyTask(); }
        "#,
        probes: &[("massiveData", true)],
        hot: false,
    },
    Case {
        name: "user_example_tiered",
        source: r#"
            function heavyTask() {
              const massiveData = new Array(1_000).fill("data");
              weak.massiveData = new WeakRef(massiveData);
              return function () { return massiveData.length; };
            }
            function make() { return heavyTask(); }
        "#,
        probes: &[("massiveData", true)],
        hot: true,
    },
    Case {
        name: "sibling_capture",
        source: r#"
            function make() {
              const big = {tag: 'sibling'}; weak.big = new WeakRef(big);
              const sibling = () => big.tag; sibling();
              return () => 1;
            }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "sibling_capture_kept_binding",
        source: r#"
            function make() {
              const big = {tag: 'other'}; weak.big = new WeakRef(big);
              const used = {tag: 'used'}; weak.used = new WeakRef(used);
              const sibling = () => big.tag; sibling();
              return () => used.tag;
            }
        "#,
        probes: &[("big", false), ("used", true)],
        hot: true,
    },
    Case {
        name: "uncaptured_local",
        source: r#"
            function make() {
              const big = {tag: 'local'}; weak.big = new WeakRef(big);
              return () => 1;
            }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "uncaptured_parameter",
        source: r#"
            function inner(value) { return () => 1; }
            function make() { const big = {tag: 'parameter'}; weak.big = new WeakRef(big); return inner(big); }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "arguments_captured_by_sibling",
        source: r#"
            function inner(value) { const sibling = () => arguments[0]; sibling(); return () => 1; }
            function make() { const big = {tag: 'arguments'}; weak.big = new WeakRef(big); return inner(big); }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "arguments_read_by_closure",
        source: r#"
            function inner(value) { return () => arguments.length; }
            function make() { const big = {tag: 'read'}; weak.big = new WeakRef(big); return inner(big); }
        "#,
        probes: &[("big", true)],
        hot: true,
    },
    Case {
        name: "receiver_of_non_arrow_closure",
        source: r#"
            function inner() { const sibling = () => this; sibling(); return function () { return 1; }; }
            function make() { const big = {tag: 'receiver'}; weak.big = new WeakRef(big); return inner.call(big); }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "receiver_read_by_arrow",
        source: r#"
            function inner() { return () => this.tag; }
            function make() { const big = {tag: 'arrow'}; weak.big = new WeakRef(big); return inner.call(big); }
        "#,
        probes: &[("big", true)],
        hot: true,
    },
    Case {
        name: "block_sibling",
        source: r#"
            function make() {
              const keep = 1;
              { const big = {tag: 'block'}; weak.big = new WeakRef(big); const sibling = () => big; sibling(); }
              return () => keep;
            }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "loop_body_siblings",
        source: r#"
            function make() {
              let count = 0;
              for (let i = 0; i < 3; i++) {
                const big = {tag: 'loop' + i}; weak['big' + i] = new WeakRef(big);
                const sibling = () => big; sibling(); count++;
              }
              return () => count;
            }
        "#,
        probes: &[("big0", false), ("big1", false), ("big2", false)],
        hot: true,
    },
    Case {
        name: "loop_body_keeps_its_iteration",
        source: r#"
            function make() {
              let chosen;
              for (let i = 0; i < 3; i++) {
                const big = {tag: 'iteration' + i}; weak['big' + i] = new WeakRef(big);
                const closure = () => big; if (i === 1) chosen = closure;
              }
              return chosen;
            }
        "#,
        probes: &[("big0", false), ("big1", true), ("big2", false)],
        hot: true,
    },
    Case {
        name: "loop_iteration_shares_outer_binding",
        source: r#"
            function make() {
              const outer = {tag: 'outer'}; weak.outer = new WeakRef(outer);
              const other = {tag: 'other'}; weak.other = new WeakRef(other);
              let chosen;
              for (let i = 0; i < 3; i++) {
                const big = {tag: 'iteration' + i}; weak['big' + i] = new WeakRef(big);
                const sibling = () => other; sibling();
                const closure = () => big.tag + outer.tag; if (i === 2) chosen = closure;
              }
              if (chosen() !== 'iteration2outer') throw new Error('loop closure');
              return chosen;
            }
        "#,
        probes: &[
            ("outer", true),
            ("other", false),
            ("big0", false),
            ("big1", false),
            ("big2", true),
        ],
        hot: true,
    },
    Case {
        name: "catch_clause_sibling",
        source: r#"
            function make() {
              const big = {tag: 'catch'}; weak.big = new WeakRef(big);
              try { throw big; } catch (error) { const sibling = () => error; sibling(); }
              return () => 1;
            }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "nested_closure_keeps_outer_binding",
        source: r#"
            function make() {
              const outer = {tag: 'outer'}; weak.outer = new WeakRef(outer);
              const other = {tag: 'other'}; weak.other = new WeakRef(other);
              const sibling = () => other; sibling();
              return function middle() { return () => outer.tag; };
            }
        "#,
        probes: &[("outer", true), ("other", false)],
        hot: true,
    },
    Case {
        name: "generator_yielded_closure",
        source: r#"
            function* generator() { const big = {tag: 'generator'}; weak.big = new WeakRef(big); yield () => 1; }
            function make() { const iterator = generator(); const closure = iterator.next().value; iterator.next(); return closure; }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "async_function_closure",
        source: r#"
            async function body(out) { const big = {tag: 'async'}; weak.big = new WeakRef(big); out.closure = () => 1; }
            function make() { const out = {}; body(out); return out.closure; }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "class_constructor_closure",
        source: r#"
            class Holder { constructor() { const big = {tag: 'constructor'}; weak.big = new WeakRef(big); this.closure = () => 1; } }
            function make() { return new Holder().closure; }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "class_method_closure",
        source: r#"
            class Holder { method() { const big = {tag: 'method'}; weak.big = new WeakRef(big); return () => 1; } }
            function make() { return new Holder().method(); }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "class_method_super_home",
        source: r#"
            class Base { tag() { return 'base'; } }
            class Derived extends Base {
              method() {
                const big = {tag: 'home'}; weak.big = new WeakRef(big);
                const sibling = () => big; sibling();
                return () => super.tag();
              }
            }
            function make() { const closure = new Derived().method(); if (closure() !== 'base') throw new Error('super'); return closure; }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "class_private_field_closure",
        source: r#"
            class Holder {
              #secret = {tag: 'secret'};
              method() {
                weak.secret = new WeakRef(this.#secret);
                const big = {tag: 'private'}; weak.big = new WeakRef(big);
                const sibling = () => big; sibling();
                const self = this;
                return () => self.#secret.tag;
              }
            }
            function make() { const closure = new Holder().method(); if (closure() !== 'secret') throw new Error('private'); return closure; }
        "#,
        probes: &[("secret", true), ("big", false)],
        hot: true,
    },
    Case {
        name: "class_field_initializer_reads_enclosing",
        source: r#"
            function make() {
              const seed = {tag: 'seed'}; weak.seed = new WeakRef(seed);
              const big = {tag: 'field'}; weak.big = new WeakRef(big);
              const sibling = () => big; sibling();
              // The constructor runs its field initializer on its own environment.
              class Holder { field = seed.tag; }
              return () => new Holder().field;
            }
        "#,
        probes: &[("seed", true), ("big", false)],
        hot: true,
    },
    Case {
        name: "new_target_read_by_arrow",
        source: r#"
            function Maker() {
              const big = {tag: 'new.target'}; weak.big = new WeakRef(big);
              const sibling = () => big; sibling();
              this.closure = () => new.target;
            }
            function make() { const closure = new Maker().closure; if (closure() !== Maker) throw new Error('new.target'); return closure; }
        "#,
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "global_var_reassigned_by_function",
        source: r#"
            // The script's own assignment leaves a copy in its root environment, which the
            // kept closure's scope chain reaches; reads of a global var go to the global object.
            var holder = {tag: 'global'}; weak.holder = new WeakRef(holder);
            function make() { holder = null; return () => holder; }
        "#,
        probes: &[("holder", false)],
        hot: true,
    },
    Case {
        name: "direct_eval_keeps_scope",
        source: r#"
            function make() { const big = {tag: 'eval'}; weak.big = new WeakRef(big); return () => eval('big'); }
        "#,
        probes: &[("big", true)],
        hot: true,
    },
    Case {
        name: "sibling_direct_eval_keeps_scope",
        source: r#"
            function make() {
              const big = {tag: 'eval sibling'}; weak.big = new WeakRef(big);
              const sibling = () => eval('1'); sibling();
              return () => 1;
            }
        "#,
        // The sibling's direct eval may name `big`, but only while the sibling lives; the
        // kept closure runs no eval and names nothing.
        probes: &[("big", false)],
        hot: true,
    },
    Case {
        name: "with_keeps_scope",
        source: r#"
            function make() {
              const big = {tag: 'with'}; weak.big = new WeakRef(big); const object = {};
              return function () { with (object) { return big; } };
            }
        "#,
        probes: &[("big", true)],
        hot: true,
    },
    Case {
        name: "many_closures_over_one_scope",
        source: r#"
            function make() {
              const a = {tag: 'a'}; weak.a = new WeakRef(a);
              const b = {tag: 'b'}; weak.b = new WeakRef(b);
              const c = {tag: 'c'}; weak.c = new WeakRef(c);
              const big = {tag: 'unread'}; weak.big = new WeakRef(big);
              const sibling = () => big; sibling();
              const readers = [() => a.tag, () => b.tag, () => c.tag, () => a.tag + b.tag, () => b.tag + c.tag, () => c.tag + a.tag];
              return () => readers.map(read => read()).join();
            }
        "#,
        // Seven kept closures of distinct functions reach `make`'s environment: their demands
        // cost more than tracing its slots whole (`PartialEnvironment::whole_cost`), so the
        // trace reads it whole and keeps `big` while they live, a bounded loss of precision.
        probes: &[("a", true), ("b", true), ("c", true), ("big", true)],
        hot: true,
    },
    Case {
        name: "every_record_family",
        source: r#"
            function make() {
              const key = {tag: 'key'}; weak.key = new WeakRef(key);
              const value = {tag: 'value'}; weak.value = new WeakRef(value);
              const lost = {tag: 'lost'};
              const lostValue = {tag: 'lost value'}; weak.lostValue = new WeakRef(lostValue);
              const map = new WeakMap([[key, value], [lost, lostValue]]);
              const keys = [key, 'a string beside the key'][Symbol.iterator]();
              const settled = {tag: 'settled'}; weak.settled = new WeakRef(settled);
              const promise = Promise.resolve(settled);
              const awaited = {tag: 'awaited'}; weak.awaited = new WeakRef(awaited);
              const never = new Promise(() => {});
              async function waiting() { const held = awaited; await never; return held; }
              const suspended = waiting();
              const yielded = {tag: 'yielded'}; weak.yielded = new WeakRef(yielded);
              function* generate() { yield yielded; }
              const generator = generate();
              return () => [map, keys, promise, never, suspended, generator].length;
            }
        "#,
        // Each kept probe is reached through records of other families as well as the scope:
        // the key through the array iterator, the awaited object through the suspended
        // activation `never`'s reaction resumes, the yielded one through the generator.
        probes: &[
            ("key", true),
            ("value", true),
            ("lostValue", false),
            ("settled", true),
            ("awaited", true),
            ("yielded", true),
        ],
        hot: false,
    },
];
