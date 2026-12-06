//! VM regressions: gc survivor roots.

use super::super::{DEFAULT_PROPERTY_ATTRIBUTES, property_key::PropertyKey};
use super::*;

/// The `source` text of `promoted_locals_preserve_order_and_survive_collection`.
const PROMOTED_LOCALS_PRESERVE_ORDER_AND_SURVIVE_COLLECTION_SOURCE: &str = r#"
      function read(value) {
        var index = 0;
        while (index < 5000) {
          var discarded = {};
          index++;
        }
        return value.answer;
      }
      function ordered(value) { return value - (value = 2); }
      function destructured(value) {
        ({ field: value } = { field: 3 });
        return value;
      }
      function held(x, i) { var r = x[i] + x[++i] + x[++i]; return r * 10 + i; }
      function keyed(x, i) { x[i] = x[++i] * 10; return x.join() + ":" + i; }
      function window(i) { var a = [i, ++i, i++, i]; return a.join() + ":" + i; }
      function compound(i) { i += i++ + ++i; return i; }
      // A `var` read before its first write is undefined, whatever an earlier frame left
      // in the register it moved to.
      function dirty() { var a = "stale", b = "stale"; return a + b; }
      function unset(o) { var n; (function (e) { e.k = 1; })(n || (o.x = n = {})); return typeof o.x + ":" + n.k; }
      print(read({ answer: 42 }));
      print(ordered(5));
      print(destructured(9));
      print(held([10, 20, 30, 40], 0));
      print(keyed([1, 2, 3, 4], 0));
      print(window(0));
      print(compound(2));
      dirty();
      print(unset({}));
    "#;

#[test]
fn promoted_locals_preserve_order_and_survive_collection() {
    let source = PROMOTED_LOCALS_PRESERVE_ORDER_AND_SURVIVE_COLLECTION_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "promoted-parameter.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "42",
            "3",
            "3",
            "602",
            "20,2,3,4:1",
            "0,1,1,2:2",
            "8",
            "object:1"
        ]
    );

    // Every binding here stays in a register, including those written inside expressions.
    assert_eq!(program.function(1).local_registers.len(), 3);
    assert_eq!(program.function(2).local_registers.len(), 1);
    assert_eq!(program.function(3).local_registers.len(), 1);
}

#[test]
fn shape_roots_keep_symbols_and_active_accessors_alive() {
    let program = Engine::specialize("", "shape-roots.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    symbol_shape_roots_follow_their_objects(&mut vm, &program);
    active_accessor_roots_follow_the_property(&mut vm, &program);
}

/// A symbol held only by the shape of two objects dies once both objects are released.
fn symbol_shape_roots_follow_their_objects(vm: &mut Vm, program: &quench_runtime::ResidualProgram) {
    let symbol = vm
        .heap
        .alloc_symbol(quench_runtime::heap::SymbolData::public(None));
    let symbol_weak = vm.core.heap.weak_handle(symbol).unwrap();
    let symbol_shape = vm.transition_property_shape(0, PropertyKey::symbol(symbol));
    let first =
        vm.core
            .heap
            .alloc_object_with_properties(Value::NULL, symbol_shape, &[Value::UNDEFINED]);
    let second =
        vm.core
            .heap
            .alloc_object_with_properties(Value::NULL, symbol_shape, &[Value::UNDEFINED]);
    let first_root = vm.core.heap.root(first);
    let second_root = vm.core.heap.root(second);

    vm.collect_now(program);
    assert_eq!(vm.core.heap.weak_value(symbol_weak), Some(symbol));
    assert!(vm.core.heap.release_root(first_root));
    assert!(vm.core.heap.release_root(second_root));
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(symbol_weak).is_none());
}

/// The getter of an accessor property stays alive while the property is active, and dies
/// once the property is replaced by a data property.
fn active_accessor_roots_follow_the_property(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
) {
    let atom = vm.intern_atom("field");
    let data_shape = vm.transition_shape(0, atom);
    let owner = vm
        .heap
        .alloc_object_with_properties(Value::NULL, data_shape, &[Value::UNDEFINED]);
    let getter = vm.core.heap.alloc_string("getter".into());
    let getter_weak = vm.core.heap.weak_handle(getter).unwrap();
    vm.set_property_attributes(
        owner,
        PropertyKey::string(atom),
        super::super::PropertyAttributes {
            accessor: true,
            getter: Some(getter),
            ..DEFAULT_PROPERTY_ATTRIBUTES
        },
    );
    let owner_root = vm.core.heap.root(owner);
    vm.collect_now(program);
    assert_eq!(vm.core.heap.weak_value(getter_weak), Some(getter));

    vm.set_property_attributes(
        owner,
        PropertyKey::string(atom),
        DEFAULT_PROPERTY_ATTRIBUTES,
    );
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(getter_weak).is_none());
    assert!(vm.core.heap.release_root(owner_root));
}

#[test]
fn young_runs_of_survivors_keep_their_values_across_collections() {
    // Pairs whose values the inline slots cannot hold and three-field receivers take young
    // runs (`ValueArena::young_run_padded`); most die young and a few survive, some growing
    // past their run after it moved, some held only by a weak reference or registered for
    // finalization. Survivors' values, identity and weak targets survive every collection;
    // the dead ones' finalization runs; kept ones never finalize.
    let source = "function P(a, b, c) { this.a = a; this.b = b; this.c = c; }\n\
         var big = 0x40000000, keep = [], weak = [], finalized = 0, wrong = '';\n\
         var registry = new FinalizationRegistry(function (token) { if (token === 'kept') wrong = 'kept finalized'; else finalized++; });\n\
         var result = 'pending';\n\
         function check(p, i) { return p.a === i && p.b.x === i * 3 + big && p.b.y === i && p.c === i + big && (p.d === undefined || p.d === i * 2); }\n\
         (async function () {\n\
           for (var i = 0; i < 60000; i++) {\n\
             var p = new P(i, { x: i * 3 + big, y: i }, i + big);\n\
             if (i % 997 === 0) { keep.push(p); registry.register(p, 'kept'); }\n\
             if (i % 997 === 500) { var q = keep[keep.length - 1]; q.d = q.a * 2; q.e = 'grown'; }\n\
             if (i % 4999 === 0) weak.push([new WeakRef(keep[keep.length - 1]), keep[keep.length - 1].a]);\n\
             if (i % 3001 === 0) registry.register({ x: big + i, y: i }, i);\n\
             if (i % 1000 === 0) await i;\n\
           }\n\
           for (var j = 0; j < 400000 && finalized === 0; j++) await { x: big + j, y: j };\n\
           for (var k = 0; k < keep.length; k++) if (!check(keep[k], k * 997)) wrong = 'value of ' + k;\n\
           for (var w = 0; w < weak.length; w++) { var t = weak[w][0].deref(); if (t !== keep[weak[w][1] / 997] || !check(t, weak[w][1])) wrong = 'weak ' + w; }\n\
           result = wrong || (finalized > 0 ? 'ok' : 'none finalized');\n\
         })();";
    for policy in quench_runtime::MemoryPolicy::ALL {
        assert_eq!(
            global_text_under(policy, source, "result"),
            "ok",
            "{policy:?}"
        );
    }
}

#[test]
fn retracing_a_wide_shape_chain_carries_its_lookup_index() {
    // The second wrapper of a long string follows the first one's cached dictionary
    // transitions; each step must reuse the index the first built, not derive one per
    // shape (SunSpider tagcloud: quadratic time and over 4 GB).
    let source = "var text = 'x'.repeat(20000);\n\
         String.prototype.wrapped = function () { return ('(' + this + ')').length; };\n\
         var lengths = [text.wrapped(), text.wrapped(), text.wrapped()];\n\
         var result = lengths.join();";
    assert_eq!(global_text(source, "result"), "20002,20002,20002");
}

#[test]
fn private_names_resolve_per_class_across_collections() {
    // Each class evaluation has its own private names; resolution is memoized per
    // environment and must still reject foreign objects across collections.
    let source = "function make() { return class { #x = 1; get() { return this.#x; } has(o) { return #x in o; } read(o) { return o.#x; } }; }\n\
         var A = make(), B = make(), a = new A(), b = new B(), out = [];\n\
         for (let round = 0; round < 3; round++) { out.push(a.get(), b.get(), a.has(b), a.has(a)); for (let i = 0; i < 50000; i++) ({ i }); }\n\
         try { a.read(b); } catch (error) { out.push(error.constructor.name); }\n\
         var result = out.join();";
    assert_eq!(
        global_text(source, "result"),
        "1,1,false,true,1,1,false,true,1,1,false,true,TypeError"
    );
}

/// Allocates an environment with no program and no bindings, returning its value.
fn alloc_empty_environment(vm: &mut Vm) -> Value {
    vm.core
        .heap
        .alloc_environment(
            quench_runtime::Value::NULL,
            u32::MAX,
            Vec::<Value>::new().into_boxed_slice().into(),
            quench_runtime::heap::EnvironmentScopeRef::new(
                quench_runtime::heap::EnvironmentScope {
                    program: None,
                    root_eval_scope: false,
                    binding_site_pc: None,
                    dynamic_bindings: vec![].into(),
                    with_objects: Box::default(),
                },
            ),
        )
        .0
}

/// A method cache entry at `shape` calling function `function` of the main program, which
/// closes over `environment`.
fn user_method_cache(shape: u32, function: u32, environment: Value) -> MethodCache {
    MethodCache {
        shape,
        atom: 0,
        proto: quench_runtime::Value::NULL,
        callee: quench_runtime::Value::NULL,
        guard: super::super::EMPTY_METHOD_GUARD,
        target: Some(CallTarget::User(
            super::super::program_store::ProgramId::MAIN,
            function,
            environment,
        )),
    }
}

#[test]
fn method_cache_gc_retains_live_and_rejects_reused_handles() {
    let mut vm = Vm::new(TestHost::default());
    let live = alloc_empty_environment(&mut vm);
    let dead = alloc_empty_environment(&mut vm);
    vm.field_state
        .method_caches
        .push([user_method_cache(1, 1, live), user_method_cache(2, 2, dead)]);
    vm.field_state
        .method_cache_sites
        .entry(0)
        .or_default()
        .push(0);
    vm.core.heap.collect([live]);
    vm.retain_live_method_caches();
    assert!(matches!(
        vm.field_state.method_caches[0][0].target,
        Some(CallTarget::User(_, 1, env)) if env == live
    ));
    assert!(vm.field_state.method_caches[0][1].target.is_none());

    let reused = alloc_empty_environment(&mut vm);
    assert_eq!(reused, dead);
    assert!(vm.field_state.method_caches[0][1].target.is_none());
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_call_continuations_preserve_throw_and_gc_roots() {
    assert_lane_matches_interpreter(
        r#"
      const marker = {};
      function callee(object, shouldThrow) {
        $262.gc();
        if (shouldThrow) throw marker;
        return object.value;
      }
      function caller(shouldThrow) {
        const live = { value: 40 };
        try { return callee(live, ...[shouldThrow]) + 2; }
        catch (error) { return error === marker ? live.value + 2 : -1; }
      }
      var result = 0;
      for (let index = 0; index < 48; index++) result = caller(index === 47);
      if (result !== 42) throw Error('call continuation lost result or live object');
    "#,
        "js-jit-general-call-continuation.js",
        &["result"],
    );
}

/// A hoisted `var` whose `.length` is read before its assignment runs reads `undefined`
/// (Node v22 oracle): the fused field read of a promoted local counts as a read, so the
/// local's register starts `undefined`.
#[test]
fn fused_field_reads_of_promoted_locals_see_undefined_before_assignment() {
    let source = r#"
      function beforeDecl() { try { return b.length; } catch (e) { return e.constructor.name; } var b = arguments; }
      var out = [];
      for (var r = 0; r < 3; r++) out.push(String(beforeDecl(1, 2)));
      print(out.join(','));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "fused-read-before-assignment.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["TypeError,TypeError,TypeError"]
    );
}

#[test]
fn lane_bodies_keep_the_callees_they_inline_across_collections() {
    // Node oracle: each round's closure reads and writes its own round's binding. A body
    // that inlined an earlier round's closure must not take a later closure that reuses its
    // dead record for it, nor that closure's freed environment.
    let source = r#"(function () {
      function Runner(step) { this.step = step; }
      Runner.prototype.run = function (n) { let total = 0; for (let i = 0; i < n; i++) total += this.step(i); return total; };
      let sum = 0;
      for (let round = 0; round < 40; round++) {
        let seen = round;
        const runner = new Runner(function (i) { seen = seen + 1; return (i & 3) + round; });
        const got = runner.run(200);
        if (got !== 200 * round + 300 || seen !== round + 200) throw Error('round ' + round + ': ' + got + ' ' + seen);
        sum += got;
        // Garbage enough for collections between rounds, as the benchmark's runs make.
        let garbage = [];
        for (let i = 0; i < 4000; i++) garbage.push({ i, next: garbage[i - 1] });
      }
      globalThis.answer = sum;
    })();"#;
    let program = Engine::specialize(source, "lane-callee-roots.js").unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.program_state.programs.enable_js_lane_methods();
        vm.set_execution_mode(mode);
        if let Err(error) = vm.execute(&program) {
            panic!("{mode:?}: {error:?}");
        }
        let atom = vm.intern_atom("answer");
        assert_eq!(
            vm.own_property(vm.core.realm.globals, atom)
                .and_then(Value::as_number),
            Some((0..40).map(|round| f64::from(200 * round + 300)).sum())
        );
    }
}

#[test]
fn lane_leaf_calls_survive_collections_their_getters_make() {
    // A leaf's field read that meets a getter makes the leaf an activation before the
    // getter's (`getter_activation_in_lane`), so the object in the leaf's register survives the
    // collections the getter's allocations make; a leaf's concatenation allocates too.
    let source = r#"
      var holder = { get x() { var a = []; for (var k = 0; k < 64; k++) a.push({ k: k }); return a.length; } };
      function rd(o, p) { var t = p.y; var g = o.x; return t.k + g; }
      function cat(a, b) { return a + b; }
      function run() {
        var s = 0, str = "";
        for (var i = 0; i < 20000; i++) { s = (s + rd(holder, { y: { k: i & 7 } })) | 0; str = cat("v", i); }
        return s + " " + str;
      }
      print(run());
    "#;
    let (printed, collections) = leaf_call_output(source, "leaf-collections.js");
    assert_eq!(printed, ["1350000 v19999"]);
    assert!(collections > 0, "the getters' allocations collect");
}

const YOUNG_ARRAY_SOURCE: &str = "var big = 0x40000000, keep = [], weak = [], finalized = 0, wrong = '', log = [];\n\
         var registry = new FinalizationRegistry(function (token) { if (token === 'kept') wrong = 'kept finalized'; else finalized++; });\n\
         function sum(a) { var s = 0; for (var k = 0; k < a.length; k++) s += (k in a) ? (typeof a[k] === 'number' ? a[k] : 1) : 100; return s; }\n\
         var result = 'pending';\n\
         (async function () {\n\
         for (var i = 0; i < 60000; i++) {\n\
         var a = [i, i + 1, { x: i }];\n\
         var b = [i + big, 0.5];\n\
         if (a[2].x !== i || b[0] !== i + big) wrong = 'fresh ' + i;\n\
         if (i % 997 === 0) { keep.push(a); registry.register(a, 'kept'); }\n\
         if (i % 997 === 500) { var q = keep[keep.length - 1]; for (var g = 0; g < 20; g++) q.push(g * 2); q[1] = 'w'; }\n\
         if (i % 4999 === 0) weak.push([new WeakRef(keep[keep.length - 1]), keep.length - 1]);\n\
         if (i % 3001 === 0) registry.register([big, i], i);\n\
         if (i % 1000 === 0) await i;\n\
         }\n\
         for (var j = 0; j < 400000 && finalized === 0; j++) await [big, j];\n\
         for (var k = 0; k < keep.length; k++) {\n\
         var e = keep[k], n = k * 997;\n\
         if (e[0] !== n || e[2].x !== n) wrong = 'value of ' + k;\n\
         if (k < keep.length - 1 && (e.length !== 23 || e[1] !== 'w' || e[22] !== 38)) wrong = 'grown ' + k + ' ' + e.length;\n\
         }\n\
         for (var w = 0; w < weak.length; w++) if (weak[w][0].deref() !== keep[weak[w][1]]) wrong = 'weak ' + w;\n\
         // Holes, length, delete.\n\
         var h = [1, 2, 3]; h.length = 6; log.push(h.length, 4 in h, sum(h));\n\
         h.length = 2; log.push(JSON.stringify(h)); delete h[0]; log.push(0 in h, h.length, sum(h));\n\
         var hh = [1, , 3]; log.push(1 in hh, hh.length, JSON.stringify(hh)); hh[5] = 6; log.push(hh.length, sum(hh));\n\
         // Sort, splice, concat.\n\
         var s = [3, 1, 2]; s.sort(); log.push(s.join());\n\
         var sp = [1, 2, 3, 4]; var removed = sp.splice(1, 2, 'a', 'b', 'c'); log.push(sp.join(), removed.join());\n\
         var c = [1, 2].concat([3], 4, [[5]]); log.push(c.length, JSON.stringify(c));\n\
         // Spread.\n\
         var src = [7, 8]; var sp2 = [0, ...src, 9, ...'ab']; log.push(JSON.stringify(sp2));\n\
         // Typed and packed transitions.\n\
         var t = [1, 2, 3]; t[1] = 1.5; log.push(t.join()); t[2] = 'x'; log.push(t.join()); t[1] = 2; t[2] = 3; log.push(t.reduce(function (x, y) { return x + y; }));\n\
         var u = [1, 2]; u.push(undefined); log.push(u.length, u[2] === undefined, 2 in u); u.pop(); u.pop(); log.push(u.join());\n\
         var f = Object.freeze([1, 2]); try { f[0] = 9; } catch (err) {} log.push(f[0]);\n\
         var same = [5, 6]; var alias = same; alias[0] = 50; log.push(same[0]);\n\
         result = (wrong || 'ok ' + log.join('|')) + (finalized > 0 ? '' : ' none finalized');\n\
         })();";

#[test]
fn young_array_elements_keep_array_semantics_across_collections() {
    // Small array literals take young runs of elements (`ArrayElements::young`): most die
    // young, and a few survive, then grow and are written past their run; some are held only
    // by a weak reference or registered for finalization. Holes, length changes, delete,
    // sort, splice, concat, spread, freezing, aliasing and int32/double/tagged transitions on
    // small arrays read as in Node (v22.23).
    let source = YOUNG_ARRAY_SOURCE;
    // Node's log; Node runs no finalization callback between microtasks, where Quench's
    // collections run one for the dead registered arrays.
    let expected = "ok 6|false|306|[1,2]|false|2|102|false|3|[1,null,3]|6|310|1,2,3|1,a,b,c,4|2,3|5|[1,2,3,4,[5]]|[0,7,8,9,\"a\",\"b\"]|1,1.5,3|1,1.5,x|6|3|true|true|1|1|50";
    for policy in quench_runtime::MemoryPolicy::ALL {
        assert_eq!(
            global_text_under(policy, source, "result"),
            expected,
            "{policy:?}"
        );
    }
}

const PROTOTYPE_VALIDITY_SOURCE: &str = r#"
        class Other {}
        globalThis.other = new Other();
        globalThis.pair = [1, 2];
        globalThis.growOther = () => { Other.prototype.extra = 1; };
        globalThis.patchIterator = () => {
            Object.getPrototypeOf(Object.getPrototypeOf([][Symbol.iterator]())).marker = 1;
        };
    "#;

/// The global binding `name` of `vm`'s realm.
fn global_binding(vm: &mut Vm, name: &str) -> Value {
    let atom = vm.intern_atom(name);
    vm.own_property(vm.core.realm.globals, atom).unwrap()
}

/// Calls the global function `name` of `program` with no arguments.
fn call_global_function(vm: &mut Vm, program: &quench_runtime::ResidualProgram, name: &str) {
    let function = global_binding(vm, name);
    vm.call_value(program, function, Value::UNDEFINED, &[])
        .unwrap();
}

/// A proof keyed on a chain's cell (`Vm::iterator_absence_proof`) survives a change to an
/// unrelated, watched prototype and retires at a change on its chain.
#[test]
fn a_proof_survives_an_unrelated_prototype_change() {
    let program =
        Engine::specialize(PROTOTYPE_VALIDITY_SOURCE, "prototype-validity-proofs.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let pair = global_binding(&mut vm, "pair");
    let key = PropertyKey::string(vm.atom_state.runtime_atoms.iterator_return);
    let proto = vm.iteration_prototypes.array_iterator_proto;
    assert!(
        vm.array_pattern_fits(pair, 1),
        "an intact pair fits a one-element pattern"
    );
    assert!(
        vm.iterator_absence_proved(proto, key),
        "the fit proves the array iterator lacks `return`"
    );
    call_global_function(&mut vm, &program, "growOther");
    assert!(
        vm.iterator_absence_proved(proto, key),
        "a change off the chain keeps the proof"
    );
    call_global_function(&mut vm, &program, "patchIterator");
    assert!(
        !vm.iterator_absence_proved(proto, key),
        "a change to %IteratorPrototype% retires it"
    );
    assert!(
        vm.array_pattern_fits(pair, 1),
        "and the next fit proves it again"
    );
    assert!(vm.iterator_absence_proved(proto, key));
}
