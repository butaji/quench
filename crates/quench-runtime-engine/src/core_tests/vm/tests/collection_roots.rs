//! VM regressions: collection roots.

use super::*;

#[test]
fn collection_construction_survives_gc_in_iterator_and_entry_callbacks() {
    let source = r#"
      const out=[];
      for (const C of [Map, Set, WeakMap, WeakSet]) {
        const pair=C===Map || C===WeakMap;
        const key={rank:1}, value={answer:42}; let once=false, observed;
        const method=pair?'set':'add';
        const descriptor=Object.getOwnPropertyDescriptor(C.prototype,method);
        Object.defineProperty(C.prototype,method,{configurable:true,get(){
          $262.gc();
          return function(k,v){observed=k;$262.gc();return Reflect.apply(descriptor.value,this,pair?[k,v]:[k])};
        }});
        const iterable={ [Symbol.iterator]() {
          $262.gc();
          return {next() {
            $262.gc();
            if (once) return {done:true}; once=true;
            return {done:false,value:pair?{
              get 0() {$262.gc();return {rank:1}},
              get 1() {$262.gc();return value}
            }:key};
          }};
        }};
        const result=new C(iterable);
        Object.defineProperty(C.prototype,method,descriptor);
        out.push(pair?result.get(observed)===value && observed.rank===1:result.has(key) && observed===key);
      }
      let closed=0;
      try { new Map({[Symbol.iterator](){return {next(){return {value:17,done:false}},return(){$262.gc();closed++;return {done:true}}}}}); }
      catch(error) {out.push(error.name,closed);}
      if (JSON.stringify(out)!=='[true,true,true,true,"TypeError",1]') throw new Error(JSON.stringify(out));
    "#;
    for specialized in [false, true] {
        run_collection_constructor_gc_script(source, specialized);
    }
}

/// Runs the collection-constructor GC script once, compiled or specialized.
fn run_collection_constructor_gc_script(source: &str, specialized: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let program = if specialized {
        Engine::specialize(source, "collection-constructor-gc.js")
    } else {
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "collection-constructor-gc.js",
            kind: quench_runtime::SourceKind::Script,
        })
    }
    .unwrap();
    vm.execute(&program).unwrap();
}

#[test]
fn collection_records_back_maps_sets_groups_and_prototypes() {
    // Maps and Sets live in the collection record family: a group, a prototype, a stored
    // field and a weak key each reach them through the record, not a legacy slot.
    // (`proto.has(7)` throws per spec: `proto` has no [[SetData]], so the Set is asked through its prototype link.)
    let source = "var out = [];\n\
         var m = new Map([[1, 'a'], [2, 'b']]);\n\
         var g = Map.groupBy([1, 2, 3], function (x) { return x % 2 ? 'odd' : 'even'; });\n\
         out.push(m.size, m.get(2), g.get('odd').join('/'), g.size);\n\
         var proto = Object.create(new Set([7]));\n\
         out.push(Object.getPrototypeOf(proto).has(7), proto instanceof Set, Object.getPrototypeOf(proto) instanceof Set);\n\
         out.push(JSON.stringify(m), Object.prototype.toString.call(new Set()));\n\
         var holder = { inner: m }; holder.inner.set(3, 'c'); out.push(holder.inner.size);\n\
         var wm = new WeakMap(); wm.set(m, 1); out.push(wm.get(m));\n\
         var result = out.join();";
    assert_eq!(
        global_text(source, "result"),
        "2,b,1/3,2,true,true,true,{},[object Set],3,1"
    );
}

#[test]
fn private_data_values_survive_collection_and_release_without_their_receiver() {
    let source = r#"
class Base {constructor(object){return object}}
function make(){return class extends Base {#x;constructor(object,value){super(object);this.#x=value}read(){return this.#x}}}
globalThis.A=make();globalThis.B=make();globalThis.first={value:1};globalThis.second={value:2};globalThis.instance={};
new A(instance,first);new B(instance,second);
"#;
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let program = compile(source, "private-data-roots.js").unwrap();
        let mut vm = Vm::new(TestHost::default());
        vm.execute(&program).unwrap();
        let mut weak = Vec::new();
        for name in ["first", "second"] {
            let atom = vm.intern_atom(name);
            let value = vm.own_property(vm.core.realm.globals, atom).unwrap();
            let strong = vm.core.heap.root(value);
            weak.push(vm.embedding_host_weak_root(strong).unwrap());
            vm.core.heap.release_root(strong);
            vm.set_property(vm.core.realm.globals, atom, Value::UNDEFINED)
                .unwrap();
        }
        vm.collect_now(&program);
        for root in &weak {
            assert!(vm.embedding_host_weak_value(*root).is_some());
        }
        let instance = vm.intern_atom("instance");
        vm.set_property(vm.core.realm.globals, instance, Value::UNDEFINED)
            .unwrap();
        vm.collect_now(&program);
        for root in weak {
            assert!(vm.embedding_host_weak_value(root).is_none());
            vm.core.heap.release_root(root);
        }
    }
}

#[test]
fn lane_collection_methods_keep_receivers_keys_and_patched_methods() {
    // Map and Set methods run in the lane; `get`/`has` look up in place. SameValueZero keys,
    // subclasses, wrong receivers, mutation during a run and a replaced method stay exact.
    let source = r#"
      const out = [];
      const m = new Map([["a", 1], [NaN, "nan"], [0, "zero"], [{}, "obj"]]);
      const s = new Set(["x", -0, NaN]);
      const ws = new WeakSet(); const wm = new WeakMap(); const key = {}; ws.add(key); wm.set(key, 5);
      class M2 extends Map {}
      const m2 = new M2([["k", "v"]]);
      function run() {
        for (let i = 0; i < 3; i++) {
          out.push(m.get("a"), m.get(NaN), m.get(-0), m.get("missing"), m.get(), m.has("a"), m.has({}), s.has(0), s.has(NaN), s.has("y"), s.has());
          out.push(m2.get("k"), m2.has("k"), ws.has(key), wm.get(key));
          try { Map.prototype.get.call(s, "x"); } catch (e) { out.push(e.constructor.name); }
          try { Set.prototype.has.call(m, "a"); } catch (e) { out.push(e.constructor.name); }
          m.set("i" + i, i); out.push(m.get("i" + i), m.size); s.add(i); out.push(s.has(i), s.size);
          m.forEach((v, k) => { if (k === "a") out.push("fe" + v); });
          out.push([...m.keys()].length, [...s.values()].join("/"));
          m.delete("i" + i); s.delete(i);
        }
      }
      run();
      const saved = Map.prototype.get; Map.prototype.get = function (k) { return "patched:" + k; }; out.push(m.get("a")); Map.prototype.get = saved;
      print(out.join(","));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-collections.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "1,nan,zero,,,true,false,true,true,false,false,v,true,true,5,TypeError,TypeError,0,5,true,3,fe1,5,x/0/NaN,1,nan,zero,,,true,false,false,true,false,false,v,true,true,5,TypeError,TypeError,1,5,true,3,fe1,5,x/NaN/1,1,nan,zero,,,true,false,false,true,false,false,v,true,true,5,TypeError,TypeError,2,5,true,3,fe1,5,x/NaN/2,patched:a"
        ]
    );
}
